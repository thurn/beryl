// Generated from the card store by `just card header`: notes go below the end marker.
//! Ajani, Nacatl Pariah {1}{W}
//! Legendary Creature — Cat Warrior, 1/2
//!
//! When Ajani enters, create a 2/1 white Cat Warrior creature token.
//! Whenever one or more other Cats you control die, you may exile Ajani, then return him to the
//! battlefield transformed under his owner's control.
//!
//! Ajani, Nacatl Avenger
//! Legendary Planeswalker — Ajani, loyalty 3
//!
//! +2: Put a +1/+1 counter on each Cat you control.
//! 0: Create a 2/1 white Cat Warrior creature token. When you do, if you control a red permanent
//! other than Ajani, he deals damage equal to the number of creatures you control to any target.
//! −4: Each opponent chooses an artifact, a creature, an enchantment, and a planeswalker from among
//! the nonland permanents they control, then sacrifices the rest.
// End of the generated card header.

use crate::prelude::*;
use vellum_card::{SpecIx, Subject};

static CAT_WARRIOR: CardDef = Token::CatWarriorToken.card();
const CREATE_CAT: Effect = create_tokens(you(), &CAT_WARRIOR, 1);
const CATS: Filter = Filter::Subtype(Subtype::Cat);
const OTHER_CAT_DIES: Trigger = Trigger::of(TriggerEvent::Dies, Subject::Another(CATS))
    .whose(Players::You)
    .batched();
const CONTROLS_OTHER_RED_PERMANENT: Condition = Condition::Compare(
    Amount::Count(&Objects::Other(&permanents(Filter::All(&[
        Filter::Colors(Colors::RED),
        yours(),
    ])))),
    Comparison::AtLeast,
    Amount::Fixed(1),
);

pub static CARD: CardDef = card_with_shape(
    Card::AjaniNacatlPariah,
    PrintedShape::AjaniNacatlPariah,
    &[
        Printed::AjaniNacatlPariah.abilities(&[
            when_enters(&CREATE_CAT),
            Ability::triggered(&OTHER_CAT_DIES).effect(&may(
                you(),
                &sequence(&[exile(this()), return_transformed(those())]),
            )),
        ]),
        Printed::AjaniNacatlAvenger.abilities(&[
            Ability::loyalty(2).effect(&add_counters(
                permanents(Filter::All(&[CATS, yours()])),
                CounterKind::PlusOne,
                1,
            )),
            Ability::loyalty(0).effect(&sequence(&[
                CREATE_CAT,
                reflexive(Condition::Is(those(), Filter::Named(CAT_WARRIOR.name)), 3),
            ])),
            Ability::loyalty(-4).effect(&keep_by_type_sacrifice_rest(
                Players::EachOpponent,
                Filter::Not(&Filter::Types(Types::LAND)),
                &[
                    Types::ARTIFACT,
                    Types::CREATURE,
                    Types::ENCHANTMENT,
                    Types::PLANESWALKER,
                ],
            )),
            Ability::triggered(&Trigger::REFLEXIVE)
                .only_if(&CONTROLS_OTHER_RED_PERMANENT)
                .target(&TargetSpec::any_target())
                .effect(&Effect::DealDamage {
                    to: Recipients::target(SpecIx::new(0)),
                    amount: Amount::Count(&permanents(creature_you_control())),
                }),
        ]),
    ],
)
.creating(&[&CAT_WARRIOR]);

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const PARIAH: &str = Card::AjaniNacatlPariah;
    const AVENGER: &str = "Ajani, Nacatl Avenger";
    const CAT: &str = "Cat Warrior Token";
    const LIONS: &str = Card::SavannahLions;
    const RED: &str = Card::SneakAttack;
    const AVENGER_AT_THREE: Permanent = Permanent::new(PARIAH)
        .transformed()
        .counters(CounterKind::Loyalty, 3);
    const AVENGER_AT_FIVE: Permanent = Permanent::new(PARIAH)
        .transformed()
        .counters(CounterKind::Loyalty, 5);

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Ajani enters and creates a 2/1 Cat Warrior")
            .hand(P0, &[PARIAH])
            .battlefield(P0, &[Card::Plains, Card::Plains])
            .actions(&[
                ME.casts(PARIAH),
                Resolve,
                ME.creature(PARIAH, true),
                Resolve,
                ME.controls(CAT, 1),
                ME.token_pt(CAT, 2, 1),
            ]),
        Scenario::new(
            "Two simultaneous Cat deaths trigger once and Ajani can use +2 that main phase",
        )
        .interaction(&[Card::FireMagic, LIONS, Card::SilvercoatLion])
        .hand(P0, &[Card::FireMagic])
        .battlefield(P0, &[PARIAH, Card::Mountain, Prop::GreenCreature])
        .permanents(
            P0,
            &[
                Permanent::new(LIONS),
                Permanent::new(LIONS),
                Permanent::new(Card::SilvercoatLion),
            ],
        )
        .permanents(P1, &[Permanent::new(Card::SilvercoatLion)])
        .actions(&[
            ME.casts(Card::FireMagic),
            Resolve,
            ME.controls(LIONS, 0),
            stack(1),
            Resolve,
            ME.answers(DecisionKind::YesNo, Pick::Yes),
            ME.controls(PARIAH, 0),
            ME.creature(AVENGER, false),
            ME.has_loyalty(AVENGER, 3),
            ME.activates(AVENGER, 0),
            Resolve,
            ME.has_loyalty(AVENGER, 5),
            ME.pt(Card::SilvercoatLion, 3, 3),
            THEM.pt(Card::SilvercoatLion, 2, 2),
            ME.pt(Prop::GreenCreature, 2, 2),
        ]),
        Scenario::new("Declining to exile Ajani keeps the front face")
            .interaction(&[Card::FireMagic, LIONS])
            .hand(P0, &[Card::FireMagic])
            .battlefield(P0, &[PARIAH, Card::Mountain])
            .permanents(P0, &[Permanent::new(LIONS)])
            .actions(&[
                ME.casts(Card::FireMagic),
                Resolve,
                Resolve,
                ME.answers(DecisionKind::YesNo, Pick::No),
                ME.controls(PARIAH, 1),
                ME.controls(AVENGER, 0),
                ME.controls(LIONS, 0),
            ]),
        Scenario::new("Returning another Cat to hand does not trigger Ajani")
            .interaction(&[LIONS])
            .battlefield(P0, &[PARIAH])
            .permanents(P0, &[Permanent::new(LIONS)])
            .hand(P1, &[Prop::Removal])
            .battlefield(P1, &[Card::Island, Card::Island, Card::Island])
            .actions(&[
                THEM.casts(Prop::Removal),
                THEM.targets(LIONS),
                ME.controls(LIONS, 0),
                ME.has(Zone::Hand, LIONS, 1),
                ME.controls(PARIAH, 1),
                stack(0),
            ]),
        Scenario::new("Without another red permanent the zero ability only makes a Cat")
            .hand(P0, &[Card::Plains])
            .permanents(P0, &[AVENGER_AT_THREE])
            .actions(&[
                ME.activates(AVENGER, 1),
                Resolve,
                ME.controls(CAT, 1),
                stack(0),
                ME.deciding(DecisionKind::Priority, 2),
                Action::PlayLand {
                    player: P0,
                    card: Card::Plains,
                },
                THEM.life(20),
            ]),
        Scenario::new("The reflexive trigger targets a player and counts creatures on resolution")
            .interaction(&[RED])
            .battlefield(P0, &[RED, Prop::Vanilla])
            .permanents(P0, &[AVENGER_AT_THREE])
            .actions(&[
                ME.activates(AVENGER, 1),
                Resolve,
                ME.controls(CAT, 1),
                ME.targets_player(THEM),
                Resolve,
                THEM.life(18),
            ]),
        Scenario::new("Doubling Season makes two Cats and two reflexive triggers")
            .interaction(&[RED, Card::DoublingSeason])
            .battlefield(P0, &[RED, Card::DoublingSeason])
            .permanents(P0, &[AVENGER_AT_THREE])
            .actions(&[
                ME.activates(AVENGER, 1),
                Resolve,
                ME.controls(CAT, 2),
                ME.targets_player(THEM),
                ME.targets_player(THEM),
                Resolve,
                Resolve,
                THEM.life(16),
            ]),
        Scenario::new("Removing the other red permanent in response stops the damage")
            .interaction(&[Card::FalkenrathReaver, Card::LightningBolt])
            .battlefield(P0, &[Card::FalkenrathReaver, Card::Mountain])
            .permanents(P0, &[AVENGER_AT_THREE])
            .hand(P0, &[Card::LightningBolt])
            .actions(&[
                ME.activates(AVENGER, 1),
                Resolve,
                ME.targets_player(THEM),
                ME.casts(Card::LightningBolt),
                ME.targets(Card::FalkenrathReaver),
                Resolve,
                ME.has(Zone::Graveyard, Card::FalkenrathReaver, 1),
                ME.controls(CAT, 1),
                THEM.life(20),
            ]),
        Scenario::new("The opponent can keep an artifact creature for both types and keeps lands")
            .interaction(&[RED, Card::LiquimetalCoating])
            .battlefield(P0, &[Card::LiquimetalCoating])
            .permanents(P0, &[AVENGER_AT_FIVE])
            .battlefield(
                P1,
                &[
                    Prop::Artifact,
                    Prop::ColorlessCreature,
                    Prop::Vanilla,
                    RED,
                    Prop::Planeswalker,
                    Card::Plains,
                ],
            )
            .actions(&[
                ME.activates(Card::LiquimetalCoating, 0),
                ME.targets(Card::Plains),
                Resolve,
                ME.activates(AVENGER, 2),
                Resolve,
                THEM.chooses(DecisionKind::ChooseObject, Prop::ColorlessCreature),
                THEM.chooses(DecisionKind::ChooseObject, Prop::ColorlessCreature),
                THEM.controls(Prop::ColorlessCreature, 1),
                THEM.controls(RED, 1),
                THEM.controls(Prop::Planeswalker, 1),
                THEM.controls(Card::Plains, 1),
                THEM.has(Zone::Graveyard, Prop::Artifact, 1),
                THEM.has(Zone::Graveyard, Prop::Vanilla, 1),
            ]),
        Scenario::new(
            "The opponent can keep an artifact creature for one type and skip missing types",
        )
        .permanents(P0, &[AVENGER_AT_FIVE])
        .battlefield(
            P1,
            &[Prop::Artifact, Prop::ColorlessCreature, Prop::Vanilla],
        )
        .actions(&[
            ME.activates(AVENGER, 2),
            Resolve,
            THEM.chooses(DecisionKind::ChooseObject, Prop::ColorlessCreature),
            THEM.chooses(DecisionKind::ChooseObject, Prop::Vanilla),
            THEM.controls(Prop::ColorlessCreature, 1),
            THEM.controls(Prop::Vanilla, 1),
            THEM.has(Zone::Graveyard, Prop::Artifact, 1),
        ]),
        // The human answers the opponent's −4, so the spec shows the chooser to the human.
        Scenario::new("You keep one permanent of each type when the opponent uses Ajani's -4")
            .at(2, P1, TurnStep::PrecombatMain)
            .permanents(P1, &[AVENGER_AT_FIVE])
            .battlefield(
                P0,
                &[Prop::Artifact, Prop::ColorlessCreature, Prop::Vanilla],
            )
            .actions(&[
                THEM.activates(AVENGER, 2),
                Resolve,
                ME.chooses(DecisionKind::ChooseObject, Prop::Artifact),
                ME.chooses(DecisionKind::ChooseObject, Prop::Vanilla),
                ME.controls(Prop::Artifact, 1),
                ME.controls(Prop::Vanilla, 1),
                ME.has(Zone::Graveyard, Prop::ColorlessCreature, 1),
            ]),
    ];
}
