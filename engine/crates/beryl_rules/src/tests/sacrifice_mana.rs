//! Sacrifice costs on mana abilities, exercised through casting and priority.

use beryl_card::effect::build::{create_tokens, you};

use super::LAND;
use super::cast::{Game, cast};
use crate::card::{
    Ability, AbilityIx, CardDef, Cost, CostPart, Face, ManaColor, ManaSet, ObjectAbility, Types,
};
use crate::ids::Slot;
use crate::state::Zone;
use crate::{CardTable, Opt, Payment, Profile};

const COLOR: ManaColor = ManaColor::Colorless;

static SPAWN: CardDef = beryl_card::definition::card(
    "Test Spawn",
    &[Face {
        types: Types::CREATURE,
        power: Some(0),
        toughness: Some(1),
        abilities: &[Ability::mana(
            Cost::of_parts(&[CostPart::SACRIFICE]),
            ManaSet::one(COLOR),
        )],
        ..Face::EMPTY
    }],
);

static CREATE_SPAWN: CardDef = CardDef {
    tokens: &[&SPAWN],
    ..beryl_card::definition::card(
        "Test Create Spawn",
        &[Face {
            types: Types::SORCERY,
            abilities: &[Ability::spell().effect(&create_tokens(you(), &SPAWN, 1))],
            ..Face::EMPTY
        }],
    )
};

static PAY_COLORLESS: CardDef = beryl_card::definition::card(
    "Test Pay Colorless",
    &[Face {
        types: Types::ARTIFACT,
        cost: beryl_card::mana("{C}"),
        abilities: &[Ability::activated(Cost::mana(beryl_card::mana("{C}")))],
        ..Face::EMPTY
    }],
);

static MANA_BONUS: CardDef = beryl_card::definition::card(
    "Test Creature Mana Bonus",
    &[Face {
        types: Types::ENCHANTMENT,
        abilities: &[Ability::mana_change(&beryl_card::ManaChange::Adds {
            tapped: beryl_card::Tapped::A(beryl_card::Filter::Types(Types::CREATURE)),
            added: beryl_card::Added::TypeProduced,
        })],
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
