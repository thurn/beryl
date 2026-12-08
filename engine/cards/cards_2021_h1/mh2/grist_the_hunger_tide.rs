// Generated from the card store by `just card header`: notes go below the end marker.
//! Grist, the Hunger Tide {1}{B}{G}
//! Legendary Planeswalker — Grist, loyalty 3
//!
//! As long as Grist isn't on the battlefield, it's a 1/1 Insect creature in addition to its other
//! types.
//! +1: Create a 1/1 black and green Insect creature token, then mill a card. If an Insect card was
//! milled this way, put a loyalty counter on Grist and repeat this process.
//! −2: You may sacrifice a creature. When you do, destroy target creature or planeswalker.
//! −5: Each opponent loses life equal to the number of creature cards in your graveyard.
// End of the generated card header.

use crate::prelude::*;

pub static INSECT: CardDef = Token::InsectToken.card();

pub static CARD: CardDef = Printed::GristTheHungerTide
    .abilities(&[
        Ability::static_ability(&LayerSpec {
            affected: this(),
            condition: Some(Condition::Not(&Condition::OnBattlefield(this()))),
            modifications: &[
                Modification::AddTypes(Types::CREATURE),
                Modification::AddSubtype(Subtype::Insect),
                Modification::SetBasePt(&Amount::Fixed(1), &Amount::Fixed(1)),
            ],
        }),
        Ability::loyalty(1).effect(&repeat_while_then(
            you(),
            &sequence(&[create_tokens(you(), &INSECT, 1), mill(you(), 1)]),
            &Condition::Is(those(), Filter::Subtype(Subtype::Insect)),
            &add_counters(this(), CounterKind::Loyalty, 1),
        )),
        Ability::loyalty(-2).effect(&sequence(&[
            may(you(), &sacrifice_chosen(you(), creature(), 1)),
            reflexive(Condition::Did, 4),
        ])),
        Ability::loyalty(-5).effect(&Effect::LoseLife {
            player: each_opponent(),
            amount: Amount::Count(&cards_in(Zone::Graveyard, &Players::You, creature())),
        }),
        Ability::triggered(&Trigger::REFLEXIVE)
            .target(&TargetSpec::permanent(Filter::Types(
                Types::CREATURE.union(Types::PLANESWALKER),
            )))
            .effect(&destroy(target())),
    ])
    .card()
    .creating(&[&INSECT]);

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const GRIST: &str = Card::GristTheHungerTide;
    const INSECT: &str = super::INSECT.name;
    const FOREST: &str = Card::Forest;
    const ZENITH: &str = Card::GreenSunsZenith;
    const ORDER: &str = Card::NaturalOrder;
    const SCATTER: &str = Card::EssenceScatter;
    const BEAR: &str = Prop::GreenCreature;
    const BOUNCE: &str = Prop::Removal;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Green Sun's Zenith finds Grist, which enters as a planeswalker")
            .interaction(&[ZENITH])
            .battlefield(P0, &[FOREST; 4])
            .hand(P0, &[ZENITH])
            .library(P0, &[GRIST])
            .actions(&[
                ME.casts(ZENITH),
                ME.x(3),
                Resolve,
                ME.picks_up_to(GRIST),
                ME.controls(GRIST, 1),
                ME.creature(GRIST, false),
                ME.has_loyalty(GRIST, 3),
            ]),
        Scenario::new("Natural Order can put Grist onto the battlefield")
            .interaction(&[ORDER])
            .battlefield(P0, &[BEAR, FOREST, FOREST, FOREST, FOREST])
            .hand(P0, &[ORDER])
            .library(P0, &[GRIST])
            .actions(&[
                ME.casts(ORDER),
                Resolve,
                ME.picks_up_to(GRIST),
                ME.controls(GRIST, 1),
                ME.creature(GRIST, false),
                ME.has(Zone::Graveyard, BEAR, 1),
            ]),
        Scenario::new("Essence Scatter counters Grist as a creature spell")
            .interaction(&[SCATTER])
            .battlefield(P0, &[Card::Swamp, FOREST, FOREST])
            .battlefield(P1, &[Card::Island; 2])
            .hand(P0, &[GRIST])
            .hand(P1, &[SCATTER])
            .actions(&[
                ME.casts(GRIST),
                ME.pt_in(Zone::Stack, GRIST, 1, 1),
                THEM.casts(SCATTER),
                ME.has(Zone::Graveyard, GRIST, 1),
                ME.controls(GRIST, 0),
            ]),
        Scenario::new("Milling a Grist card makes its other copy gain loyalty and repeat")
            .battlefield(P0, &[GRIST])
            .library(P0, &[GRIST, FOREST, Card::Island])
            .actions(&[
                ME.activates(GRIST, 1),
                Resolve,
                ME.controls(INSECT, 2),
                ME.token_pt(INSECT, 1, 1),
                ME.colored(
                    Zone::Battlefield,
                    INSECT,
                    Colors::BLACK.union(Colors::GREEN),
                ),
                ME.has_loyalty(GRIST, 5),
                ME.has(Zone::Graveyard, GRIST, 1),
                ME.has(Zone::Graveyard, FOREST, 1),
                ME.library_top(&[Card::Island]),
            ]),
        Scenario::new("Grist repeats after milling an Insect even if its source was bounced")
            .battlefield(P0, &[GRIST])
            .battlefield(P1, &[Card::Island; 3])
            .hand(P1, &[BOUNCE])
            .library(P0, &[GRIST, FOREST, Card::Island])
            .actions(&[
                ME.activates(GRIST, 1),
                THEM.casts(BOUNCE),
                Resolve,
                ME.has(Zone::Hand, GRIST, 1),
                ME.controls(INSECT, 2),
                ME.has(Zone::Graveyard, GRIST, 1),
                ME.has(Zone::Graveyard, FOREST, 1),
                ME.library_top(&[Card::Island]),
            ]),
        Scenario::new("Grist targets a planeswalker only after the sacrifice even if Grist left")
            .battlefield(P0, &[BEAR])
            .permanents(
                P0,
                &[Permanent::new(GRIST).counters(CounterKind::Loyalty, 2)],
            )
            .battlefield(P1, &[Prop::Planeswalker, Prop::Vanilla])
            .actions(&[
                ME.activates(GRIST, 2),
                ME.has(Zone::Graveyard, GRIST, 1),
                Resolve,
                ME.yes(),
                ME.deciding(DecisionKind::Target, 2),
                ME.targets(Prop::Planeswalker),
                Resolve,
                ME.has(Zone::Graveyard, BEAR, 1),
                THEM.has(Zone::Graveyard, Prop::Planeswalker, 1),
                THEM.controls(Prop::Vanilla, 1),
            ]),
        Scenario::new("A regeneration shield saves the creature Grist targets")
            .battlefield(P0, &[GRIST, BEAR, Card::Plains])
            .battlefield(P1, &[Prop::Vanilla])
            .hand(P0, &[Prop::Regeneration])
            .actions(&[
                ME.casts(Prop::Regeneration),
                ME.targets(Prop::Vanilla),
                Resolve,
                ME.activates(GRIST, 2),
                Resolve,
                ME.yes(),
                ME.targets(Prop::Vanilla),
                Resolve,
                THEM.controls(Prop::Vanilla, 1),
                THEM.tapped(Prop::Vanilla, 1),
            ]),
        Scenario::new("Declining Grist's sacrifice leaves the creature and creates no trigger")
            .battlefield(P0, &[GRIST, BEAR])
            .battlefield(P1, &[Prop::Vanilla])
            .actions(&[
                ME.activates(GRIST, 2),
                Resolve,
                ME.no(),
                stack(0),
                ME.controls(BEAR, 1),
                THEM.controls(Prop::Vanilla, 1),
            ]),
        Scenario::new("Grist skips the sacrifice when only the opponent controls a creature")
            .battlefield(P0, &[GRIST])
            .battlefield(P1, &[Prop::Vanilla])
            .hand(P0, &[Card::Island])
            .actions(&[
                ME.activates(GRIST, 2),
                Resolve,
                ME.deciding(DecisionKind::Priority, 2),
                stack(0),
                THEM.controls(Prop::Vanilla, 1),
            ]),
        Scenario::new("Grist counts itself after paying its last five loyalty counters")
            .permanents(
                P0,
                &[Permanent::new(GRIST).counters(CounterKind::Loyalty, 5)],
            )
            .graveyard(P0, &[BEAR, FOREST])
            .actions(&[
                ME.activates(GRIST, 3),
                ME.has(Zone::Graveyard, GRIST, 1),
                Resolve,
                THEM.life(18),
            ]),
    ];
}
