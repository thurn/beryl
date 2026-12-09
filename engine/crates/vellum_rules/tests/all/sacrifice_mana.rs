//! Sacrifice costs on mana abilities, exercised through casting and priority.

use vellum_card::effect::build::{create_tokens, draw, you};

use super::LAND;
use super::cast::{Game, ISLAND, cast, index_of};
use crate::facade::card::{
    Ability, AbilityIx, CardDef, Cost, CostPart, Face, ManaColor, ManaSet, ObjectAbility, Trigger,
    Types,
};
use crate::facade::ids::Slot;
use crate::facade::state::Zone;
use crate::facade::{CardTable, DecisionKind, Opt, Payment, Profile};

const COLOR: ManaColor = ManaColor::Colorless;

static SPAWN: CardDef = vellum_card::definition::card(
    "Test Spawn",
    &[Face {
        types: Types::CREATURE,
        power: Some(0),
        toughness: Some(1),
        abilities: &[Ability::mana(
            Cost::of_parts(&[CostPart::SACRIFICE]),
            ManaSet::one(COLOR),
        )],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

static CREATE_SPAWN: CardDef = CardDef {
    tokens: &[&SPAWN],
    ..vellum_card::definition::card(
        "Test Create Spawn",
        &[Face {
            types: Types::SORCERY,
            abilities: &[Ability::spell().effect(&create_tokens(you(), &SPAWN, 1))],
            has_mana_cost: true,
            ..Face::EMPTY
        }],
    )
};

static PAY_COLORLESS: CardDef = vellum_card::definition::card(
    "Test Pay Colorless",
    &[Face {
        types: Types::ARTIFACT,
        cost: vellum_card::mana("{C}"),
        abilities: &[Ability::activated(Cost::mana(vellum_card::mana("{C}")))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

static MANA_BONUS: CardDef = vellum_card::definition::card(
    "Test Creature Mana Bonus",
    &[Face {
        types: Types::ENCHANTMENT,
        abilities: &[Ability::mana_change(&vellum_card::ManaChange::Adds {
            tapped: vellum_card::Tapped::A(vellum_card::Filter::Types(Types::CREATURE)),
            added: vellum_card::Added::TypeProduced,
        })],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

fn with_spawn(payment: Payment, tapped: bool) -> (Game, Slot) {
    static CARDS: CardTable = CardTable::new(&[&LAND, &CREATE_SPAWN, &PAY_COLORLESS, &MANA_BONUS]);
    let deck = &[
        (35, LAND.name),
        (1, MANA_BONUS.name),
        (1, CREATE_SPAWN.name),
        (1, PAY_COLORLESS.name),
    ];
    let mut g = Game::with(
        &CARDS,
        deck,
        Profile {
            payment,
            ..Profile::EXACT
        },
    );
    let maker = g.give(g.me, CREATE_SPAWN.name, Zone::Hand);
    g.pick(cast(maker));
    g.pass_both();
    let slot = g
        .s
        .battlefield()
        .iter()
        .copied()
        .find(|&slot| g.s.object(slot).is_token() && g.s.definition_name(&g.t, slot) == SPAWN.name)
        .expect("the sorcery created a Spawn");
    assert!(g.s.object(slot).is_summoning_sick());
    if tapped {
        g.s.board().set_tapped(slot, true);
    }
    (g, slot)
}

#[test]
fn sacrifice_only_mana_pays_for_spells_and_abilities() {
    for payment in [Payment::Manual, Payment::Greedy, Payment::KeepMostPayable] {
        for activated in [false, true] {
            // Keep the token freshly created in both cases. The untapped case isolates the
            // restriction on creatures that just came under a player's control.
            let (mut g, spawn) = with_spawn(payment, activated);
            let source = g.s.object_ref(spawn);
            if activated {
                let slot = g.give(g.me, PAY_COLORLESS.name, Zone::Battlefield);
                g.pick(Opt::Activate {
                    slot,
                    ability: ObjectAbility::Own(AbilityIx::new(0)),
                });
            } else {
                let spell = g.give(g.me, PAY_COLORLESS.name, Zone::Hand);
                g.pick(cast(spell));
                assert_eq!(g.s.object(spell).zone(), Zone::Stack);
            }
            assert_eq!(g.s.stack().len(), 1, "{payment:?}");
            assert!(g.s.current(source).is_none(), "{payment:?}");
            assert_eq!(g.s.player(g.me).mana()[COLOR], 0, "{payment:?}");
        }
    }
}

#[test]
fn sacrifice_only_mana_can_be_floated_at_priority() {
    for tapped in [false, true] {
        let (mut g, spawn) = with_spawn(Payment::Manual, tapped);
        // Keep an action available so the engine gives the player priority.
        g.give(g.me, LAND.name, Zone::Hand);
        let source = g.s.object_ref(spawn);
        g.pick(Opt::Mana {
            slot: spawn,
            color: COLOR,
        });
        assert!(g.s.current(source).is_none());
        assert_eq!(g.s.player(g.me).mana()[COLOR], 1);
    }
}

#[test]
fn sacrifice_only_mana_does_not_trigger_a_tap_bonus() {
    let (mut g, spawn) = with_spawn(Payment::KeepMostPayable, false);
    g.s.set_summoning_sick(g.s.permanent_at(spawn).unwrap(), false);
    g.give(g.me, MANA_BONUS.name, Zone::Battlefield);
    let spell = g.give(g.me, PAY_COLORLESS.name, Zone::Hand);

    g.pick(cast(spell));
    assert_eq!(g.s.object(spell).zone(), Zone::Stack);
    assert_eq!(g.s.player(g.me).mana()[COLOR], 0);
}

static PRICED_SOURCE: CardDef = vellum_card::definition::card(
    "Test Priced Sacrifice Source",
    &[Face {
        types: Types::ARTIFACT,
        abilities: &[
            Ability::mana(
                Cost::of(
                    vellum_card::mana("{1}"),
                    &[CostPart::TAP, CostPart::SACRIFICE],
                ),
                ManaSet::any_color(1),
            ),
            Ability::triggered(&Trigger::DIES).effect(&draw(you(), 1)),
            Ability::tap_for_mana(ManaSet::one(ManaColor::Blue)),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

static RED_SPELL: CardDef = vellum_card::definition::card(
    "Test Red Spell",
    &[Face {
        types: Types::SORCERY,
        cost: vellum_card::mana("{R}"),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

static TWO_COLOR_PRICE: CardDef = vellum_card::definition::card(
    "Test Two-Color Price",
    &[Face {
        types: Types::ARTIFACT,
        abilities: &[
            Ability::mana(
                Cost::of(
                    vellum_card::mana("{W}{U}"),
                    &[CostPart::TAP, CostPart::SACRIFICE],
                ),
                ManaSet::one(ManaColor::Red),
            ),
            Ability::tap_for_mana(ManaSet::one(ManaColor::Blue)),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

fn with_priced_source(payment: Payment) -> (Game, Slot, Slot) {
    static CARDS: CardTable = CardTable::new(&[&LAND, &ISLAND, &PRICED_SOURCE, &RED_SPELL]);
    let mut g = Game::with(
        &CARDS,
        &[
            (34, LAND.name),
            (4, ISLAND.name),
            (1, PRICED_SOURCE.name),
            (1, RED_SPELL.name),
        ],
        Profile {
            payment,
            ..Profile::EXACT
        },
    );
    g.s.set_profile(Profile {
        full_control: Some(g.me),
        taps_mana: Some(g.me),
        ..g.s.profile()
    });
    let source = g.give(g.me, PRICED_SOURCE.name, Zone::Battlefield);
    let spell = g.give(g.me, RED_SPELL.name, Zone::Hand);
    (g, source, spell)
}

#[test]
fn priced_sacrifice_mana_at_priority_pays_before_asking_for_color() {
    for payment in [Payment::Manual, Payment::KeepMostPayable] {
        let (mut g, source, _) = with_priced_source(payment);
        let activate = Opt::Activate {
            slot: source,
            ability: ObjectAbility::Own(AbilityIx::new(0)),
        };
        let plain = Opt::Activate {
            slot: source,
            ability: ObjectAbility::Own(AbilityIx::new(2)),
        };
        let decision = g.current();
        assert!(index_of(&decision, plain).is_some());
        assert!(index_of(&decision, activate).is_none());

        let island = g.give(g.me, ISLAND.name, Zone::Battlefield);
        let land = g.give(g.me, LAND.name, Zone::Battlefield);
        let original = g.s.object_ref(source);
        g.pick(activate);
        let d = g.current();
        if payment == Payment::Manual {
            assert_eq!(d.kind, DecisionKind::ManaPayment);
            assert!(index_of(&d, plain).is_none());
            assert!(
                index_of(
                    &d,
                    Opt::Mana {
                        slot: source,
                        color: ManaColor::Blue
                    }
                )
                .is_none()
            );
            g.pick(Opt::Mana {
                slot: island,
                color: ManaColor::Blue,
            });
            assert!(g.s.object(island).is_tapped());
        } else if d.kind == DecisionKind::PaymentPlan {
            g.choose(crate::facade::Choice(0));
        }
        assert_ne!(g.s.object(island).is_tapped(), g.s.object(land).is_tapped());
        assert!(g.s.current(original).is_none());
        assert_eq!(g.s.object(source).zone(), Zone::Graveyard);
        let d = g.current();
        assert_eq!(d.kind, DecisionKind::ChooseObject);
        assert_eq!(d.len(), 5);
        assert!(g.s.stack().is_empty());
        assert_eq!(g.s.player(g.me).mana().amounts(), [0; 6]);

        g.pick(Opt::Number(ManaColor::Red.index() as u8));
        assert_eq!(g.s.player(g.me).mana()[ManaColor::Red], 1);
        g.decide();
        assert_eq!(g.s.stack().len(), 1);
        let drawn = g.on_top(g.me, LAND.name);
        g.pass_both();
        assert_eq!(g.s.object(drawn).zone(), Zone::Hand);
    }
}

#[test]
fn priced_sacrifice_solver_agrees_with_reference_and_consumes_the_source() {
    for payment in [Payment::Manual, Payment::Greedy, Payment::KeepMostPayable] {
        let (mut g, source, spell) = with_priced_source(payment);
        let cost = vellum_card::mana("{R}");
        for expected in [false, true] {
            if expected {
                g.give(g.me, ISLAND.name, Zone::Battlefield);
            }
            g.current();
            assert_eq!(
                crate::facade::reference::reference_sequences(&g.s, &g.t, g.me, cost),
                Some(expected),
            );
            assert_eq!(g.offers_cast(spell), expected, "{payment:?}");
        }

        // Let the payment proceed automatically when its only legal option is forced.
        g.s.set_profile(Profile {
            payment,
            ..Profile::EXACT
        });
        g.pick(cast(spell));
        assert_eq!(g.s.object(spell).zone(), Zone::Stack);
        assert_eq!(g.s.object(source).zone(), Zone::Graveyard);
        assert_eq!(g.s.player(g.me).mana().amounts(), [0; 6]);
        g.s.set_profile(Profile {
            full_control: Some(g.me),
            ..g.s.profile()
        });
        g.decide();
        assert_eq!(g.s.stack().len(), 2, "the death trigger is above the spell");
    }
}

#[test]
fn priced_sacrifice_manual_payment_keeps_the_activated_source_excluded() {
    static CARDS: CardTable = CardTable::new(&[&LAND, &PRICED_SOURCE, &TWO_COLOR_PRICE]);
    let mut g = Game::with(
        &CARDS,
        &[
            (38, LAND.name),
            (1, PRICED_SOURCE.name),
            (1, TWO_COLOR_PRICE.name),
        ],
        Profile {
            payment: Payment::Manual,
            ..Profile::EXACT
        },
    );
    g.s.set_profile(Profile {
        full_control: Some(g.me),
        taps_mana: Some(g.me),
        ..g.s.profile()
    });
    let land = g.give(g.me, LAND.name, Zone::Battlefield);
    let filter = g.give(g.me, PRICED_SOURCE.name, Zone::Battlefield);
    let source = g.give(g.me, TWO_COLOR_PRICE.name, Zone::Battlefield);
    g.s.add_mana(g.me, None, COLOR, 1).unwrap();
    let activation = |slot| Opt::Activate {
        slot,
        ability: ObjectAbility::Own(AbilityIx::new(0)),
    };
    g.pick(activation(source));
    g.pick(activation(filter));

    // White from the filter would require blue from the permanent whose price is being paid.
    // The payment must make blue instead and get white from the land.
    assert_eq!(g.s.player(g.me).mana()[ManaColor::Blue], 1);
    g.pick(Opt::Pool(ManaColor::Blue));
    assert!(g.s.object(land).is_tapped());
    assert_eq!(g.s.object(filter).zone(), Zone::Graveyard);
    assert_eq!(g.s.object(source).zone(), Zone::Graveyard);
    assert_eq!(g.s.player(g.me).mana()[ManaColor::Red], 1);
}
