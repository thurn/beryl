use super::{
    Ability, COLOR_CAULDRON, COLORED_CREATURE, CardDef, CardTable, Cost, CostPart, DRAW_ONE_EFFECT,
    DecisionKind, Face, Game, ISLAND, ManaColor, ManaPool, Opt, Payment, Profile,
    TEST_SACRIFICE_OUTLET, Types, Zone,
};
use crate::facade::ids::Slot;
use crate::facade::state::ZoneKey;
use vellum_card::{
    AbilityIx, CounterKind, Filter, Governed, ObjectAbility, Players, RuleChange, When,
};

fn activate(slot: Slot) -> Opt {
    Opt::Activate {
        slot,
        ability: ObjectAbility::Own(AbilityIx::new(0)),
    }
}

fn complete_payment(g: &mut Game, color: ManaColor) {
    match g.current().kind {
        DecisionKind::ManaPayment => g.pick(Opt::Pool(color)),
        DecisionKind::PaymentPlan => g.pick(Opt::Plan(0)),
        kind => assert_eq!(kind, DecisionKind::Priority),
    }
    assert_eq!(g.current().kind, DecisionKind::Priority);
}

fn outlet_game(payment: Payment) -> (Game, Slot, Slot, Slot) {
    static CARDS: CardTable = CardTable::new(&[
        &COLORED_CREATURE,
        &COLOR_CAULDRON,
        &TEST_SACRIFICE_OUTLET,
        &ISLAND,
    ]);
    let deck = &[
        (4, COLORED_CREATURE.name),
        (4, COLOR_CAULDRON.name),
        (4, TEST_SACRIFICE_OUTLET.name),
        (28, ISLAND.name),
    ];
    let mut g = Game::with(
        &CARDS,
        deck,
        Profile {
            payment,
            ..Profile::EXACT
        },
    );
    let creature = g.give(g.me, COLORED_CREATURE.name, Zone::Battlefield);
    let permission = g.give(g.me, COLOR_CAULDRON.name, Zone::Battlefield);
    let outlet = g.give(g.me, TEST_SACRIFICE_OUTLET.name, Zone::Battlefield);
    (g, creature, permission, outlet)
}

#[test]
fn any_color_outlet_keeps_the_source_when_white_mana_is_unavailable() {
    for payment in [Payment::KeepMostPayable, Payment::Manual] {
        let (mut g, creature, permission, outlet) = outlet_game(payment);
        g.give(g.me, ISLAND.name, Zone::Battlefield);
        g.pick(activate(creature));
        g.pick(activate(outlet));
        // The outlet has exactly one legal sacrifice and the engine takes it immediately.
        assert_eq!(g.s.object(outlet).zone(), Zone::Graveyard);
        assert_eq!(g.s.object(permission).zone(), Zone::Battlefield);
        complete_payment(&mut g, ManaColor::Colorless);
        assert_eq!(g.s.stack().len(), 1);

        let (mut g, creature, _, _) = outlet_game(payment);
        let island = g.give(g.me, ISLAND.name, Zone::Battlefield);
        g.pick(activate(creature));
        let payment = g.current();
        let island_mana = Opt::Mana {
            slot: island,
            color: ManaColor::Blue,
        };
        let choice = if payment.kind == DecisionKind::ManaPayment {
            island_mana
        } else {
            Opt::Plan(0)
        };
        g.pick(choice);
        assert!(g.s.object(island).is_tapped());
        complete_payment(&mut g, ManaColor::Blue);
        g.pass_both();
        assert_eq!(g.s.zone(ZoneKey::Of(g.me, Zone::Hand)).count(), 1);
    }
}

#[test]
fn any_color_activation_requires_funding_that_preserves_permission_or_produces_white() {
    static OUTLET: CardDef = CardDef {
        name: "Test Nonartifact Outlet",
        shape: vellum_card::definition::Shape::Single,
        faces: &[Face {
            types: Types::ENCHANTMENT,
            abilities: TEST_SACRIFICE_OUTLET.faces[0].abilities,
            has_mana_cost: true,
            ..Face::EMPTY
        }],
        tokens: &[],
    };
    static CARDS: CardTable =
        CardTable::new(&[&COLORED_CREATURE, &COLOR_CAULDRON, &OUTLET, &ISLAND]);
    let deck = &[
        (4, COLORED_CREATURE.name),
        (4, COLOR_CAULDRON.name),
        (4, OUTLET.name),
        (28, ISLAND.name),
    ];
    for payment in [Payment::KeepMostPayable, Payment::Manual, Payment::Greedy] {
        let mut g = Game::with(
            &CARDS,
            deck,
            Profile {
                payment,
                ..Profile::EXACT
            },
        );
        let creature = g.give(g.me, COLORED_CREATURE.name, Zone::Battlefield);
        let permission = g.give(g.me, COLOR_CAULDRON.name, Zone::Battlefield);
        let outlet = g.give(g.me, OUTLET.name, Zone::Battlefield);
        // The outlet's only artifact is the permanent granting the permission.
        assert!(super::super::cast::index_of(&g.current(), activate(creature)).is_none());
        g.pick(activate(outlet));
        assert_eq!(g.s.object(permission).zone(), Zone::Graveyard);
        assert_eq!(g.s.player(g.me).mana()[ManaColor::Colorless], 2);
    }
}

#[test]
fn any_color_outlet_may_sacrifice_the_source_when_white_mana_is_available() {
    for payment in [Payment::KeepMostPayable, Payment::Manual] {
        let (mut g, creature, permission, outlet) = outlet_game(payment);
        let mut pool = ManaPool::default();
        pool[ManaColor::White] = 1;
        g.s.board().set_mana(g.me, pool);
        g.pick(activate(creature));
        g.pick(activate(outlet));
        g.pick_object(permission);
        complete_payment(&mut g, ManaColor::White);
        assert_eq!(g.s.object(permission).zone(), Zone::Graveyard);
        assert_eq!(g.s.player(g.me).mana()[ManaColor::White], 0);
        assert_eq!(g.s.player(g.me).mana()[ManaColor::Colorless], 2);
    }
}

#[test]
fn any_color_activation_spends_before_removing_the_qualifying_counter() {
    static RULE: RuleChange = RuleChange {
        players: Players::You,
        what: Governed::SpendAsAnyColor(Filter::WithCounter(CounterKind::PlusOne)),
        when: When::AsUsual,
    };
    static CREATURE: CardDef = CardDef {
        name: "Test Counter Activator",
        shape: vellum_card::definition::Shape::Single,
        faces: &[Face {
            types: Types::CREATURE,
            power: Some(2),
            toughness: Some(2),
            abilities: &[
                Ability::activated(Cost::of(
                    vellum_card::mana("{R}"),
                    &[CostPart::remove(CounterKind::PlusOne)],
                ))
                .effect(&DRAW_ONE_EFFECT),
                Ability::rule_change(&RULE),
            ],
            has_mana_cost: true,
            ..Face::EMPTY
        }],
        tokens: &[],
    };
    static CARDS: CardTable = CardTable::new(&[&CREATURE, &ISLAND]);
    for payment in [Payment::KeepMostPayable, Payment::Manual, Payment::Greedy] {
        let mut g = Game::with(
            &CARDS,
            &[(4, CREATURE.name), (36, ISLAND.name)],
            Profile {
                payment,
                ..Profile::EXACT
            },
        );
        let creature = g.give(g.me, CREATURE.name, Zone::Battlefield);
        let island = g.give(g.me, ISLAND.name, Zone::Battlefield);
        g.s.board()
            .set_counters(creature, CounterKind::PlusOne, 1)
            .unwrap();
        g.pick(activate(creature));
        assert!(g.s.object(island).is_tapped());
        assert_eq!(g.s.counters_of(creature, CounterKind::PlusOne), 0);
        g.pass_both();
        assert_eq!(g.s.zone(ZoneKey::Of(g.me, Zone::Hand)).count(), 1);
    }
}

#[test]
fn any_color_plan_checks_a_mana_source_that_sacrifices_itself() {
    static SOURCE: CardDef = CardDef {
        name: "Test Self-Sacrificing Permission",
        shape: vellum_card::definition::Shape::Single,
        faces: &[Face {
            types: Types::ARTIFACT,
            abilities: &[
                Ability::rule_change(&super::SPEND_AS_ANY_COLOR_RULE),
                Ability::mana(
                    Cost::of_parts(&[CostPart::TAP, CostPart::SACRIFICE]),
                    vellum_card::ManaSet::one(ManaColor::Blue),
                ),
            ],
            has_mana_cost: true,
            ..Face::EMPTY
        }],
        tokens: &[],
    };
    static CARDS: CardTable = CardTable::new(&[&SOURCE, &COLORED_CREATURE, &ISLAND]);
    let deck = &[
        (4, SOURCE.name),
        (4, COLORED_CREATURE.name),
        (32, ISLAND.name),
    ];
    for payment in [Payment::KeepMostPayable, Payment::Manual, Payment::Greedy] {
        let mut g = Game::with(
            &CARDS,
            deck,
            Profile {
                payment,
                ..Profile::EXACT
            },
        );
        let source = g.give(g.me, SOURCE.name, Zone::Battlefield);
        let creature = g.give(g.me, COLORED_CREATURE.name, Zone::Battlefield);
        assert!(super::super::cast::index_of(&g.current(), activate(creature)).is_none());

        let island = g.give(g.me, ISLAND.name, Zone::Battlefield);
        g.pick(activate(creature));
        assert_eq!(g.current().kind, DecisionKind::Priority);
        assert!(g.s.object(island).is_tapped());
        assert_eq!(g.s.object(source).zone(), Zone::Battlefield);
    }
}
