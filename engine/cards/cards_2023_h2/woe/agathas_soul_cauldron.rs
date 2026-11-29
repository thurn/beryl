// Generated from the card store by `just card header`: notes go below the end marker.
//! Agatha's Soul Cauldron {2}
//! Legendary Artifact
//!
//! You may spend mana as though it were mana of any color to activate abilities of creatures you
//! control.
//! Creatures you control with +1/+1 counters on them have all activated abilities of all creature
//! cards exiled with Agatha's Soul Cauldron.
//! {T}: Exile target card from a graveyard. When a creature card is exiled this way, put a +1/+1
//! counter on target creature you control.
// End of the generated card header.

use crate::prelude::*;

static SPEND_AS_ANY_COLOR: RuleChange = RuleChange {
    players: Players::You,
    what: Governed::SpendAsAnyColor(creature_you_control()),
    when: When::AsUsual,
};

static CREATURE_WITH_COUNTER: Filter = Filter::All(&[
    Filter::Types(Types::CREATURE),
    Filter::Whose(&Players::You),
    Filter::WithCounter(CounterKind::PlusOne),
]);

static LENT: Lent = Lent {
    from: LentFrom::ExiledWithThis(Filter::Types(Types::CREATURE)),
    which: Lends::Activated,
};

static LEND_ABILITIES: LayerSpec = LayerSpec {
    affected: permanents(CREATURE_WITH_COUNTER),
    condition: None,
    modifications: &[Modification::Lend(&LENT)],
};

static EXILE_AND_REFLECT: Effect = sequence(&[
    exile_linked(target()),
    reflexive(Condition::Is(those(), Filter::Types(Types::CREATURE)), 3),
]);

pub static CARD: CardDef = Printed::AgathasSoulCauldron
    .abilities(&[
        Ability::rule_change(&SPEND_AS_ANY_COLOR),
        Ability::static_ability(&LEND_ABILITIES),
        Ability::activated(Cost::TAP)
            .target(&TargetSpec::one(TargetKind::GraveyardCard, Filter::Any))
            .effect(&EXILE_AND_REFLECT),
        Ability::triggered(&Trigger::REFLEXIVE)
            .target(&TargetSpec::permanent(creature_you_control()))
            .effect(&add_counters(target(), CounterKind::PlusOne, 1)),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const CAULDRON: &str = Card::AgathasSoulCauldron;

    pub const SCENARIOS: &[Scenario] = &[
        // [CR 602.2]: "To activate an ability is to put it onto the stack and pay its costs".
        // [CR 602.2]: https://yawgatog.com/resources/magic-rules/#R6022
        Scenario::new("A 1/1 creature pays seven life to draw seven cards")
            .interaction(&[Card::Griselbrand, Card::AdaptiveShimmerer])
            .permanents(
                P0,
                &[
                    Permanent::new(CAULDRON)
                        .tapped()
                        .exiled_with(&[Card::Griselbrand]),
                    Permanent::new(Card::AdaptiveShimmerer).counters(CounterKind::PlusOne, 1),
                ],
            )
            .life(P0, 20)
            .library(P0, &[Card::Island; 8])
            .actions(&[
                ME.pt(Card::AdaptiveShimmerer, 1, 1),
                ME.activates_lent(Card::AdaptiveShimmerer, 0, 0),
                Resolve,
                ME.life(13),
                ME.has_cards(Zone::Hand, 7),
            ]),
        // [CR 702.16b]: "A permanent or player with protection can't be targeted by spells
        // with the stated quality". The borrowed ability protects the borrower from Bolt.
        // [CR 702.16b]: https://yawgatog.com/resources/magic-rules/#R70216b
        Scenario::new("A borrower taps to protect itself from a red spell")
            .interaction(&[Card::MotherOfRunes, Card::LightningBolt])
            .battlefield(P0, &[CAULDRON, Prop::Vanilla, Card::Mountain])
            .graveyard(P1, &[Card::MotherOfRunes])
            .hand(P0, &[Card::LightningBolt])
            .actions(&[
                ME.activates(CAULDRON, 2),
                Resolve,
                Resolve,
                ME.casts(Card::LightningBolt),
                ME.targets(Prop::Vanilla),
                ME.activates_lent(Prop::Vanilla, 0, 0),
                ME.chooses_color(Colors::RED),
                ME.controls(Prop::Vanilla, 1),
                ME.tapped(Prop::Vanilla, 1),
            ]),
        // [CR 607.2a]: A linked ability refers only to cards exiled by its linked ability.
        // Each Cauldron lends from its own set of exiled cards.
        // [CR 607.2a]: https://yawgatog.com/resources/magic-rules/#R6072a
        Scenario::new("Two Cauldrons lend only from their own exiled cards")
            .interaction(&[Card::Griselbrand, Card::LilianasShade])
            .permanents(
                P0,
                &[
                    Permanent::new(CAULDRON)
                        .tapped()
                        .exiled_with(&[Card::Griselbrand]),
                    Permanent::new(Prop::Vanilla).counters(CounterKind::PlusOne, 1),
                    Permanent::new(Card::Swamp),
                ],
            )
            .permanents(
                P1,
                &[
                    Permanent::new(CAULDRON)
                        .tapped()
                        .exiled_with(&[Card::LilianasShade]),
                    Permanent::new(Prop::Flier).counters(CounterKind::PlusOne, 1),
                ],
            )
            .life(P0, 13)
            .library(P0, &[Card::Island; 8])
            .actions(&[
                ME.activates_lent(Prop::Vanilla, 0, 0),
                Resolve,
                ME.life(6),
                ME.has_cards(Zone::Hand, 7),
                ME.deciding(DecisionKind::Priority, 2),
            ]),
        // [CR 201.4]: Text referring to an object by name means that object. The borrowed
        // ability belongs to the borrower, so Needle checks the borrower's name.
        // [CR 201.4]: https://yawgatog.com/resources/magic-rules/#R2014
        Scenario::new("Needle naming Mother does not stop the borrower's ability")
            .interaction(&[Card::MotherOfRunes, Card::PithingNeedle])
            .permanents(
                P0,
                &[
                    Permanent::new(CAULDRON)
                        .tapped()
                        .exiled_with(&[Card::MotherOfRunes]),
                    Permanent::new(Prop::Vanilla).counters(CounterKind::PlusOne, 1),
                    Permanent::new(Card::Island),
                ],
            )
            .hand(P0, &[Card::PithingNeedle])
            .actions(&[
                ME.casts(Card::PithingNeedle),
                Resolve,
                ME.names(Card::MotherOfRunes),
                ME.activates_lent(Prop::Vanilla, 0, 0),
                Resolve,
                ME.chooses_color(Colors::RED),
                ME.tapped(Prop::Vanilla, 1),
            ]),
        Scenario::new("Needle naming the borrower stops its lent ability")
            .interaction(&[Card::MotherOfRunes, Card::PithingNeedle])
            .permanents(
                P0,
                &[
                    Permanent::new(CAULDRON)
                        .tapped()
                        .exiled_with(&[Card::MotherOfRunes]),
                    Permanent::new(Prop::Vanilla).counters(CounterKind::PlusOne, 1),
                    Permanent::new(Card::Island),
                ],
            )
            .hand(P0, &[Card::PithingNeedle, Card::Island])
            .actions(&[
                ME.casts(Card::PithingNeedle),
                Resolve,
                ME.names(Prop::Vanilla),
                ME.deciding(DecisionKind::Priority, 2),
            ]),
        // [CR 400.7]: "An object that moves from one zone to another becomes a new object
        // with no memory of, or relation to, its previous existence."
        // [CR 400.7]: https://yawgatog.com/resources/magic-rules/#R4007
        Scenario::new("A returned Cauldron no longer lends from its old exile")
            .interaction(&[Card::Flickerwisp, Card::Griselbrand])
            .permanents(
                P0,
                &[
                    Permanent::new(CAULDRON).exiled_with(&[Card::Griselbrand]),
                    Permanent::new(Prop::Vanilla)
                        .counters(CounterKind::PlusOne, 1)
                        .tapped(),
                    Permanent::new(Card::Plains),
                    Permanent::new(Card::Plains),
                    Permanent::new(Card::Plains),
                ],
            )
            .hand(P0, &[Card::Flickerwisp])
            .library(P0, &[Card::Island; 8])
            .actions(&[
                ME.casts(Card::Flickerwisp),
                Resolve,
                ME.targets(CAULDRON),
                Resolve,
                advance_to(1, TurnStep::End),
                Resolve,
                ME.controls(CAULDRON, 1),
                ME.has(Zone::Exile, Card::Griselbrand, 1),
                ME.deciding(DecisionKind::Priority, 1),
            ]),
        // [CR 605.1a]: An activated ability that could add mana, has no target and is not a
        // loyalty ability is a mana ability. The borrower pays for the spell with the white mana.
        // [CR 605.1a]: https://yawgatog.com/resources/magic-rules/#R6051a
        Scenario::new("A borrower taps for white mana to cast a spell")
            .interaction(&[Card::GoldMyr, Card::MotherOfRunes])
            .battlefield(P0, &[CAULDRON, Prop::Vanilla])
            .graveyard(P1, &[Card::GoldMyr])
            .hand(P0, &[Card::MotherOfRunes])
            .actions(&[
                ME.activates(CAULDRON, 2),
                Resolve,
                Resolve,
                ME.casts(Card::MotherOfRunes),
                Resolve,
                ME.tapped(Prop::Vanilla, 1),
                ME.controls(Card::MotherOfRunes, 1),
            ]),
        // [CR 609.4]: An effect applies only to what it specifies. The Cauldron changes
        // spending on creature abilities, not the black mana required by a creature spell.
        // [CR 609.4]: https://yawgatog.com/resources/magic-rules/#R6094
        Scenario::new("Any color pays a lent ability but not a black spell")
            .interaction(&[Card::DrudgeSkeletons])
            .battlefield(P0, &[CAULDRON, Prop::Vanilla, Card::Plains, Card::Plains])
            .graveyard(P1, &[Card::DrudgeSkeletons])
            .hand(P0, &[Card::DrudgeSkeletons, Card::Island])
            .actions(&[
                ME.activates(CAULDRON, 2),
                Resolve,
                Resolve,
                ME.activates_lent(Prop::Vanilla, 0, 0),
                Resolve,
                ME.tapped(Card::Plains, 1),
                ME.has(Zone::Hand, Card::DrudgeSkeletons, 1),
                ME.deciding(DecisionKind::Priority, 3),
            ]),
        // [CR 302.6]: A creature controlled since this turn began cannot activate its tap
        // abilities without haste.
        // [CR 302.6]: https://yawgatog.com/resources/magic-rules/#R3026
        Scenario::new("A new borrower cannot tap for Mother's ability")
            .interaction(&[Card::MotherOfRunes])
            .permanents(
                P0,
                &[
                    Permanent::new(CAULDRON)
                        .tapped()
                        .exiled_with(&[Card::MotherOfRunes]),
                    Permanent::new(Prop::Vanilla)
                        .counters(CounterKind::PlusOne, 1)
                        .sick(),
                ],
            )
            .hand(P0, &[Card::Island])
            .actions(&[ME.deciding(DecisionKind::Priority, 2)]),
        // [CR 113.7a]: An ability on the stack exists independently of its source. Losing
        // the counter removes the ability from the borrower but does not stop its resolution.
        // [CR 113.7a]: https://yawgatog.com/resources/magic-rules/#R1137a
        Scenario::new("Removing a counter removes the ability but not the activation on the stack")
            .interaction(&[Card::Griselbrand, Card::VampireHexmage])
            .permanents(
                P0,
                &[
                    Permanent::new(CAULDRON)
                        .tapped()
                        .exiled_with(&[Card::Griselbrand]),
                    Permanent::new(Prop::Vanilla).counters(CounterKind::PlusOne, 1),
                    Permanent::new(Card::VampireHexmage),
                ],
            )
            .library(P0, &[Card::Island; 8])
            .actions(&[
                ME.activates_lent(Prop::Vanilla, 0, 0),
                ME.activates(Card::VampireHexmage, 0),
                ME.targets(Prop::Vanilla),
                Resolve,
                ME.counters(Prop::Vanilla, CounterKind::PlusOne, 0),
                ME.deciding(DecisionKind::Priority, 1),
                Resolve,
                ME.life(13),
                ME.has_cards(Zone::Hand, 7),
            ]),
        // [CR 113.7a]: "Once activated or triggered, an ability exists on the stack
        // independently of its source."
        // [CR 113.7a]: https://yawgatog.com/resources/magic-rules/#R1137a
        Scenario::new("Removing the counter leaves a borrowed ability on the stack")
            .interaction(&[Card::MotherOfRunes, Card::VampireHexmage])
            .permanents(
                P0,
                &[
                    Permanent::new(CAULDRON)
                        .tapped()
                        .exiled_with(&[Card::MotherOfRunes]),
                    Permanent::new(Prop::Vanilla).counters(CounterKind::PlusOne, 1),
                    Permanent::new(Card::VampireHexmage),
                ],
            )
            .hand(P0, &[Card::Island])
            .actions(&[
                ME.activates_lent(Prop::Vanilla, 0, 0),
                ME.targets(Prop::Vanilla),
                ME.activates(Card::VampireHexmage, 0),
                ME.targets(Prop::Vanilla),
                Resolve,
                ME.counters(Prop::Vanilla, CounterKind::PlusOne, 0),
                Resolve,
                ME.chooses_color(Colors::RED),
                ME.deciding(DecisionKind::Priority, 2),
            ]),
        // [CR 603.12]: A reflexive trigger checks whether the action occurred.
        // [CR 603.12]: https://yawgatog.com/resources/magic-rules/#R60312
        Scenario::new("Exiling a noncreature card puts no counter on a creature")
            .interaction(&[Card::ManaCrypt, Card::PithingNeedle])
            .permanents(
                P0,
                &[
                    Permanent::new(CAULDRON),
                    Permanent::new(Prop::Vanilla).counters(CounterKind::PlusOne, 1),
                ],
            )
            .graveyard(P1, &[Card::ManaCrypt])
            .hand(P0, &[Card::PithingNeedle, Card::Island])
            .actions(&[
                ME.activates(CAULDRON, 2),
                Resolve,
                THEM.has(Zone::Exile, Card::ManaCrypt, 1),
                ME.counters(Prop::Vanilla, CounterKind::PlusOne, 1),
                ME.deciding(DecisionKind::Priority, 2),
            ]),
        // [CR 702.87a]: "Level up is an activated ability". The level abilities are static,
        // so the borrower keeps its own power and toughness at level two.
        // [CR 702.87a]: https://yawgatog.com/resources/magic-rules/#R70287a
        Scenario::new("A borrower levels up without gaining the level abilities")
            .interaction(&[Card::StudentOfWarfare])
            .battlefield(P0, &[CAULDRON, Prop::Vanilla, Card::Plains, Card::Plains])
            .graveyard(P1, &[Card::StudentOfWarfare])
            .actions(&[
                ME.activates(CAULDRON, 2),
                Resolve,
                Resolve,
                ME.activates_lent(Prop::Vanilla, 0, 0),
                Resolve,
                ME.activates_lent(Prop::Vanilla, 0, 0),
                Resolve,
                ME.counters(Prop::Vanilla, CounterKind::Level, 2),
                ME.pt(Prop::Vanilla, 3, 2),
            ]),
        Scenario::new(
            "A creature you control with a +1/+1 counter gains exiled activated abilities",
        )
        .interaction(&[Card::LilianasShade])
        .battlefield(P0, &[CAULDRON, Prop::Vanilla, Card::Swamp])
        .graveyard(P1, &[Card::LilianasShade])
        .actions(&[
            ME.activates(CAULDRON, 2),
            Resolve,
            Resolve,
            ME.activates_lent(Prop::Vanilla, 0, 0),
            Resolve,
            ME.pt(Prop::Vanilla, 4, 3),
        ]),
        Scenario::new(
            "A creature you control without a +1/+1 counter does not gain exiled abilities",
        )
        .interaction(&[Card::LilianasShade])
        .battlefield(P0, &[CAULDRON, Prop::Flier, Prop::Vanilla, Card::Swamp])
        .graveyard(P1, &[Card::LilianasShade])
        .actions(&[
            ME.activates(CAULDRON, 2),
            Resolve,
            ME.deciding(DecisionKind::Target, 2),
            ME.targets(Prop::Flier),
            Resolve,
            ME.deciding(DecisionKind::Priority, 2),
        ]),
        Scenario::new("An opponent's creature with a +1/+1 counter does not gain exiled abilities")
            .interaction(&[Card::LilianasShade])
            .permanents(
                P0,
                &[
                    Permanent::new(CAULDRON),
                    Permanent::new(Prop::Vanilla).tapped(),
                ],
            )
            .permanents(
                P1,
                &[
                    Permanent::new(Prop::Flier).counters(CounterKind::PlusOne, 1),
                    Permanent::new(Card::Swamp),
                ],
            )
            .graveyard(P1, &[Card::LilianasShade])
            .actions(&[
                ME.activates(CAULDRON, 2),
                Resolve,
                Resolve,
                advance_to(2, TurnStep::PrecombatMain),
                THEM.deciding(DecisionKind::Priority, 2),
            ]),
        Scenario::new(
            "You may spend mana of any color to activate abilities of creatures you control",
        )
        .interaction(&[Card::DrudgeSkeletons])
        .battlefield(P0, &[CAULDRON, Card::DrudgeSkeletons, Card::Plains])
        .actions(&[
            ME.activates(Card::DrudgeSkeletons, 0),
            Resolve,
            ME.tapped(Card::Plains, 1),
        ]),
        // Under an opponent's Mana Flare no land is a source the cached funds count, so the
        // reference check for abilities once compared the plain funds, which saw only the
        // pool, and found that they disagreed with the reference about the Plains paying {B}.
        Scenario::new("Lands under an opponent's Mana Flare pay a creature's ability")
            .interaction(&[Card::DrudgeSkeletons, Card::ManaFlare])
            .battlefield(P0, &[CAULDRON, Card::DrudgeSkeletons, Card::Plains])
            .battlefield(P1, &[Card::ManaFlare])
            .actions(&[
                ME.activates(Card::DrudgeSkeletons, 0),
                Resolve,
                ME.tapped(Card::Plains, 1),
            ]),
        Scenario::new("An opponent cannot spend mana of any color for their creatures' abilities")
            .interaction(&[Card::DrudgeSkeletons])
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[CAULDRON])
            .battlefield(P1, &[Card::DrudgeSkeletons, Card::Plains])
            .hand(P1, &[Card::Island])
            .actions(&[THEM.deciding(DecisionKind::Priority, 2)]),
        Scenario::new("Noncreature permanents do not get the mana-spending rule")
            .interaction(&[Card::StaffOfTheStoryteller])
            .permanents(
                P0,
                &[
                    Permanent::new(CAULDRON),
                    Permanent::new(Card::StaffOfTheStoryteller).counters(CounterKind::Story, 1),
                    Permanent::new(Card::Island),
                ],
            )
            .hand(P0, &[Card::Island])
            .actions(&[ME.deciding(DecisionKind::Priority, 2)]),
    ];
}
