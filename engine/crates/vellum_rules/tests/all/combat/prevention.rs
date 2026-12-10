//! Turn-long combat damage shields (CR 615.3 and 615.12).

use vellum_card::prelude::{
    Ability, CardDef, Cost, Effect, Face, Filter, Governed, Keywords, Players, PreventSide,
    RuleChange, TargetSpec, Types, When, card, prevent_all_combat_damage, sequence, target,
};

use super::{Game, OGRE, SENTRY, stop_at};
use crate::facade::card::ObjectAbility;
use crate::facade::combat::damage;
use crate::facade::ids::Slot;
use crate::facade::replacement::event::Recipient;
use crate::facade::{CardTable, DecisionKind, Decklist, GameTable, Opt, Profile, TurnStep};
use vellum_kernel::PlayerSet;
use vellum_kernel::format::Format;

static ATTACKER: CardDef = card(
    "Test Duelist",
    &[Face {
        types: Types::CREATURE,
        power: Some(2),
        toughness: Some(4),
        keywords: Keywords::DOUBLE_STRIKE,
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

static ATTACKING_CREATURE: TargetSpec = TargetSpec::permanent(Filter::All(&[
    Filter::Types(Types::CREATURE),
    Filter::Attacking,
]));

const fn shield(effect: &'static Effect) -> Ability {
    Ability::activated(Cost::TAP)
        .target(&ATTACKING_CREATURE)
        .effect(effect)
}

static LAND: CardDef = card(
    "Test Shield Land",
    &[Face::EMPTY.types(Types::LAND).abilities(&[
        shield(&prevent_all_combat_damage(target(), PreventSide::To)),
        shield(&prevent_all_combat_damage(target(), PreventSide::By)),
        shield(&sequence(&[
            Effect::Untap(target()),
            prevent_all_combat_damage(target(), PreventSide::ToAndBy),
        ])),
    ])],
);

static UNPREVENTABLE: CardDef = card(
    "Test Unpreventable Damage",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::ENCHANTMENT)
        .abilities(&[Ability::rule_change(&RuleChange {
            players: Players::EachPlayer,
            what: Governed::PreventDamage,
            when: When::Never,
        })])],
);

static CARDS: CardTable = CardTable::new(&[&ATTACKER, &LAND, &OGRE, &SENTRY, &UNPREVENTABLE]);
const DECK: &Decklist = &[
    (8, ATTACKER.name),
    (12, LAND.name),
    (8, OGRE.name),
    (8, SENTRY.name),
    (4, UNPREVENTABLE.name),
];

fn game(attacker: &str, blocker: Option<&str>) -> (Game, Slot, Slot, Option<Slot>) {
    let table = GameTable::new(Format::CONSTRUCTED, &CARDS, [DECK, DECK]).unwrap();
    let mut g = Game::with_table(table, 1);
    let land = g.put(g.attacker, LAND.name);
    let attacker = g.put(g.attacker, attacker);
    let blocker = blocker.map(|name| g.put(g.defender(), name));
    g.pass_to_combat();
    g.pick(DecisionKind::Attacker, Opt::attack(attacker));
    stop_at(&mut g, TurnStep::DeclareAttackers);
    (g, land, attacker, blocker)
}

fn activate(g: &mut Game, land: Slot, ability: u8) {
    g.pick(
        DecisionKind::Priority,
        Opt::Activate {
            slot: land,
            ability: ObjectAbility::own(ability),
        },
    );
    loop {
        g.expect(DecisionKind::Priority);
        if g.s.stack().is_empty() {
            break;
        }
        g.pick(DecisionKind::Priority, Opt::Pass);
    }
    g.s.set_profile(Profile::EXACT);
}

#[test]
fn combat_prevention_checks_the_source_and_recipient_sides_independently() {
    for (ability, damage_to_attacker, blocker_lives) in [(0, 0, false), (1, 3, true), (2, 0, true)]
    {
        let (mut g, land, attacker, blocker) = game(ATTACKER.name, Some(OGRE.name));
        let blocker = blocker.unwrap();
        activate(&mut g, land, ability);
        g.pick(DecisionKind::Blocker, Opt::Block(blocker));
        g.finish_combat();
        assert_eq!(g.s.object(attacker).damage(), damage_to_attacker);
        assert_eq!(g.on_battlefield(blocker), blocker_lives);
        if blocker_lives {
            assert_eq!(
                g.s.object(blocker).damage(),
                0,
                "both strikes were prevented"
            );
        }
        assert!(g.steps().contains(&TurnStep::FirstStrikeDamage));
        assert!(g.steps().contains(&TurnStep::CombatDamage));
    }
}

#[test]
fn combat_prevention_allows_noncombat_damage_and_expires_at_cleanup() {
    // This attacker has vigilance so untapping it does nothing. The shield still begins.
    let (mut g, land, attacker, blocker) = game(SENTRY.name, Some(OGRE.name));
    let blocker = blocker.unwrap();
    assert!(!g.s.object(attacker).is_tapped());
    activate(&mut g, land, 2);

    for (source, recipient) in [(attacker, blocker), (blocker, attacker)] {
        let source = g.s.object_ref(source);
        let to = Recipient::Permanent(g.s.object_ref(recipient));
        let mut deal = crate::facade::game::Game::new(&mut g.s, &g.t, &mut g.x.events);
        assert_eq!(damage::deal(&mut deal, source, to, 1, false).unwrap(), 1);
    }
    g.pick(DecisionKind::Blocker, Opt::Block(blocker));
    g.finish_combat();
    assert_eq!(g.s.object(attacker).damage(), 1);
    assert_eq!(g.s.object(blocker).damage(), 1);

    let turn = g.s.turn().number() + 1;
    super::stop_at_turn(&mut g, turn, TurnStep::PrecombatMain);
    assert!(!g.s.has_prevention_shields());
}

#[test]
fn damage_that_cannot_be_prevented_ignores_combat_shields() {
    let (mut g, land, _, _) = game(ATTACKER.name, None);
    activate(&mut g, land, 2);
    g.put(g.attacker, UNPREVENTABLE.name);
    g.finish_combat();
    assert_eq!(g.life(g.defender()), 16);
    assert!(g.s.has_prevention_shields());
}

#[test]
fn activating_after_combat_damage_untaps_without_undoing_damage() {
    for step in [TurnStep::CombatDamage, TurnStep::EndOfCombat] {
        let (mut g, land, attacker, _) = game(ATTACKER.name, None);
        let turn = g.s.turn().number();
        super::stop_at_turn(&mut g, turn, step);
        g.s.set_profile(Profile {
            hides_pointless: PlayerSet::EVERYONE,
            ..g.s.profile()
        });
        assert_eq!(g.life(g.defender()), 16);
        assert!(g.s.object(attacker).is_tapped());
        activate(&mut g, land, 2);
        assert!(!g.s.object(attacker).is_tapped());
        assert_eq!(g.life(g.defender()), 16);
    }
}
