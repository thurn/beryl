//! Cumulative upkeep ([`Ability::cumulative_upkeep`]), a life cost paid as an effect resolves
//! ([`Effect::Unless`] of [`CostPart::Life`]), a static prevention of all damage to a player
//! ([`Replacement::prevents_damage_to`]) and a rule that the creatures a filter accepts can't
//! attack ([`Governed::Attack`] of [`Objects::All`]): the four abilities of a land like Glacial
//! Chasm, each on a card of its own.

use vellum_card::prelude::{
    Ability, CardDef, Cost, CostPart, CounterKind, Effect, Face, Governed, ManaCost, Objects,
    Players, Purpose, Replacement, RuleChange, Trigger, TurnStep, Types, When, card,
    creature_you_control, deal_damage_to, lose_life, sacrifice, this, you,
};

use super::LAND;
use super::cast::{Game, cast};
use crate::facade::decision::Refusal;
use crate::facade::ids::Slot;
use crate::facade::observation::Observation;
use crate::facade::state::Zone;
use crate::facade::{CardTable, Choice, Decision, DecisionKind, Decklist, Opt, Profile};

/// "Cumulative upkeep {1}"
static REMORA: CardDef = card(
    "Test Remora",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::ENCHANTMENT)
        .abilities(&[Ability::cumulative_upkeep(Cost::mana(ManaCost::generic(1)))])],
);

/// "Cumulative upkeep—Pay 2 life."
static CHASM: CardDef = card(
    "Test Chasm",
    &[Face::EMPTY
        .types(Types::LAND)
        .abilities(&[Ability::cumulative_upkeep(Cost::part(&CostPart::Life(2)))])],
);

/// "At the beginning of your upkeep, sacrifice this enchantment unless you pay 4 life."
static TITHE: CardDef = card(
    "Test Tithe",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::ENCHANTMENT)
        .abilities(&[
            Ability::triggered(&Trigger::step(TurnStep::Upkeep, Players::You)).effect(
                &Effect::Unless {
                    effect: &sacrifice(this()),
                    player: you(),
                    cost: Cost::part(&CostPart::Life(4)),
                },
            ),
        ])],
);

/// "Prevent all damage that would be dealt to you."
static SHELTER: CardDef = card(
    "Test Shelter",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::ENCHANTMENT)
        .abilities(&[Ability::replacing(&Replacement::prevents_damage_to(
            Players::You,
        ))])],
);

/// "Damage can't be prevented."
static UNPREVENTABLE: CardDef = card(
    "Test Unpreventable",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::ENCHANTMENT)
        .abilities(&[Ability::rule_change(&RuleChange {
            players: Players::EachPlayer,
            what: Governed::PreventDamage,
            when: When::Never,
        })])],
);

/// "Creatures you control can't attack."
static STANDSTILL: CardDef = card(
    "Test Standstill",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::ENCHANTMENT)
        .abilities(&[Ability::rule_change(&RuleChange {
            players: Players::You,
            what: Governed::Attack {
                attackers: Objects::All {
                    zone: Zone::Battlefield,
                    filter: creature_you_control(),
                },
                unless_defender_controls: None,
            },
            when: When::Never,
        })])],
);

/// "This deals 3 damage to each player."
static QUAKE: CardDef = card(
    "Test Quake",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::SORCERY)
        .abilities(&[Ability::spell().effect(&deal_damage_to(Players::EachPlayer, 3))])],
);

/// "Each player loses 3 life."
static DRAIN: CardDef = card(
    "Test Drain",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::SORCERY)
        .abilities(&[Ability::spell().effect(&lose_life(Players::EachPlayer, 3))])],
);

/// A 2/2.
static BEAR: CardDef = card(
    "Test Upkeep Bear",
    &[Face {
        types: Types::CREATURE,
        power: Some(2),
        toughness: Some(2),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

static CARDS: CardTable = CardTable::new(&[
    &LAND,
    &REMORA,
    &CHASM,
    &TITHE,
    &SHELTER,
    &UNPREVENTABLE,
    &STANDSTILL,
    &QUAKE,
    &DRAIN,
    &BEAR,
]);

const DECK: &Decklist = &[
    (30, "Test Land"),
    (1, "Test Remora"),
    (1, "Test Chasm"),
    (1, "Test Tithe"),
    (1, "Test Shelter"),
    (1, "Test Unpreventable"),
    (1, "Test Standstill"),
    (2, "Test Quake"),
    (2, "Test Drain"),
    (2, "Test Upkeep Bear"),
];

/// Passes priority until the starting player's next upkeep asks the yes or no of `purpose`,
/// which it returns. None if that upkeep ends without asking it.
fn next_upkeep_question(g: &mut Game, purpose: Purpose) -> Option<Decision> {
    let me = g.me;
    let turn = g.s.turn().number();
    loop {
        let d = g.decide();
        if d.kind == DecisionKind::YesNo {
            assert_eq!(d.prompt.purpose, purpose, "{d:?}");
            return Some(d);
        }
        let past = g.s.turn().number() > turn
            && g.s.turn().active() == me
            && g.s.turn().step() > TurnStep::Upkeep;
        if past {
            return None;
        }
        assert_eq!(d.kind, DecisionKind::Priority, "{d:?}");
        g.choose(Choice(0));
    }
}

fn ages(g: &Game, slot: Slot) -> u8 {
    g.s.counters_of(slot, CounterKind::Age)
}

fn zone(g: &Game, slot: Slot) -> Zone {
    g.s.object(slot).zone()
}

#[test]
fn cumulative_upkeep_of_mana_asks_for_one_then_two_then_three_and_unpaid_sacrifices() {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    let me = g.me;
    let remora = g.give(me, "Test Remora", Zone::Battlefield);
    let lands: Vec<Slot> = (0..3)
        .map(|_| g.give(me, "Test Land", Zone::Battlefield))
        .collect();

    // The first upkeep: one question for {1}, and one age counter. A resolution that asks
    // is carried out again from its start once answered, so the counter is read after.
    let d = next_upkeep_question(&mut g, Purpose::UnlessPays).unwrap();
    assert_eq!(d.prompt.cost, ManaCost::generic(1));
    g.pick(Opt::Yes);
    assert_eq!(ages(&g, remora), 1);
    assert_eq!(zone(&g, remora), Zone::Battlefield);
    let tapped = |g: &Game| lands.iter().filter(|&&l| g.s.object(l).is_tapped()).count();
    assert_eq!(tapped(&g), 1, "one payment of {{1}}");

    // The second: two counters, one question for {2}, declined.
    let d = next_upkeep_question(&mut g, Purpose::UnlessPays).unwrap();
    assert_eq!(d.prompt.cost, ManaCost::generic(2));
    g.pick(Opt::Yes);
    assert_eq!(
        (ages(&g, remora), tapped(&g)),
        (2, 2),
        "{{2}} paid in the second upkeep"
    );

    // The third, after the untap step: three counters, declined.
    let d = next_upkeep_question(&mut g, Purpose::UnlessPays).unwrap();
    assert_eq!(d.prompt.cost, ManaCost::generic(3));
    g.pick(Opt::No);
    assert_eq!(zone(&g, remora), Zone::Graveyard);
}

#[test]
fn cumulative_upkeep_of_life_asks_the_total_and_a_player_who_cant_pay_it_is_not_asked() {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    let me = g.me;
    let chasm = g.give(me, "Test Chasm", Zone::Battlefield);

    let d = next_upkeep_question(&mut g, Purpose::UnlessPaysLife).unwrap();
    assert_eq!(d.prompt.count, 2);
    g.pick(Opt::Yes);
    assert_eq!((ages(&g, chasm), g.s.player(me).life()), (1, 18));

    let d = next_upkeep_question(&mut g, Purpose::UnlessPaysLife).unwrap();
    assert_eq!(d.prompt.count, 4);
    g.pick(Opt::Yes);
    assert_eq!((ages(&g, chasm), g.s.player(me).life()), (2, 14));
    assert_eq!(zone(&g, chasm), Zone::Battlefield);

    // Three counters ask for 6 life, which a player at 5 can't pay: no question, and it is
    // sacrificed (CR 118.3).
    g.s.board().set_life(me, 5);
    assert!(next_upkeep_question(&mut g, Purpose::UnlessPaysLife).is_none());
    assert_eq!(zone(&g, chasm), Zone::Graveyard);
    assert_eq!(g.s.player(me).life(), 5);
}

#[test]
fn a_life_cost_in_unless_is_offered_only_when_payable_and_paying_it_is_not_damage() {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    let me = g.me;
    let tithe = g.give(me, "Test Tithe", Zone::Battlefield);
    // Damage to the player would be prevented; paying life is losing it, which is not.
    g.give(me, "Test Shelter", Zone::Battlefield);

    let d = next_upkeep_question(&mut g, Purpose::UnlessPaysLife).unwrap();
    assert_eq!(d.prompt.count, 4);
    g.pick(Opt::Yes);
    assert_eq!(g.s.player(me).life(), 16);
    assert_eq!(zone(&g, tithe), Zone::Battlefield);

    g.s.board().set_life(me, 3);
    assert!(next_upkeep_question(&mut g, Purpose::UnlessPaysLife).is_none());
    assert_eq!(zone(&g, tithe), Zone::Graveyard);
    assert_eq!(g.s.player(me).life(), 3);
}

/// Casts a `name` from the starting player's library and resolves it.
fn resolve(g: &mut Game, name: &str) {
    let spell = g.give(g.me, name, Zone::Hand);
    g.pick(cast(spell));
    g.pass_both();
    assert!(g.s.stack().is_empty());
}

#[test]
fn damage_to_the_player_is_prevented_but_not_life_loss_or_damage_that_cant_be_prevented() {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    let (me, them) = (g.me, g.them);
    g.give(me, "Test Shelter", Zone::Battlefield);

    // Only its controller is sheltered.
    resolve(&mut g, "Test Quake");
    assert_eq!(g.s.player(me).life(), 20);
    assert_eq!(g.s.player(them).life(), 17);

    resolve(&mut g, "Test Drain");
    assert_eq!(g.s.player(me).life(), 17);
    assert_eq!(g.s.player(them).life(), 14);

    g.give(me, "Test Unpreventable", Zone::Battlefield);
    resolve(&mut g, "Test Quake");
    assert_eq!(g.s.player(me).life(), 14);
    assert_eq!(g.s.player(them).life(), 11);
}

#[test]
fn no_creature_its_controller_controls_can_attack_and_the_opponents_can() {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    let (me, them) = (g.me, g.them);
    let mine = g.give(me, "Test Upkeep Bear", Zone::Battlefield);
    let theirs = g.give(them, "Test Upkeep Bear", Zone::Battlefield);
    g.current();
    assert!(crate::facade::combat::can_declare_attackers(&g.s, &g.t));

    g.give(me, "Test Standstill", Zone::Battlefield);
    g.current();
    assert!(!crate::facade::combat::can_declare_attackers(&g.s, &g.t));
    assert_eq!(
        crate::facade::combat::attack_refusal(Observation::new(&g.s, me), &g.t, mine),
        Some(Refusal::CantAttack)
    );

    g.at(them, TurnStep::PrecombatMain);
    g.current();
    assert!(crate::facade::combat::can_declare_attackers(&g.s, &g.t));
    assert_eq!(
        crate::facade::combat::attack_refusal(Observation::new(&g.s, them), &g.t, theirs),
        None
    );
}
