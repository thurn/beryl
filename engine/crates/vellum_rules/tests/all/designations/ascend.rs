//! Ascend, the city’s blessing, and the turn facts used by its payoffs.

use vellum_card::PlayerDesignation::CitysBlessing;
use vellum_card::effect::build::{
    create_copy, create_tokens, for_each_object, if_then, permanents_controlled_by,
};
use vellum_card::{
    Condition, Governed, Keywords, LayerSpec, Modification, Objects, PlayerRules, RuleChange,
    Supertypes, When, card,
};

use super::{Ability, gain_life, sequence, to_next_turn, until_damaged, you};
use super::{CardDef, CardTable, Face, Filter, Game, LAND, Profile, Types, Zone, attack, cast_now};
use crate::facade::replacement::event::Event;
use crate::facade::state::TurnFlag;

static ASCEND: CardDef = card(
    "Test Ascend",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::CREATURE)
        .power_toughness(1, 1)
        .keywords(Keywords::ASCEND.union(Keywords::LIFELINK))
        .abilities(&[Ability::static_ability(&LayerSpec {
            affected: Objects::This,
            condition: Some(Condition::Holds(you(), CitysBlessing)),
            modifications: &[Modification::ModifyPt(2, 2)],
        })])],
);

static LEGEND: CardDef = card(
    "Test Legend",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::CREATURE)
        .supertypes(Supertypes::LEGENDARY)
        .power_toughness(1, 1)],
);
static ZERO: CardDef = card(
    "Test Zero Toughness",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::CREATURE)
        .power_toughness(1, 0)],
);
static CAT: CardDef = card(
    "Test Cat Token",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::CREATURE)
        .power_toughness(1, 1)],
);
static LOCK: CardDef = card(
    "Test Life Lock",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::ENCHANTMENT)
        .abilities(&[Ability::rule_change(&RuleChange {
            players: you(),
            what: Governed::Player(PlayerRules::LIFE_CANT_CHANGE),
            when: When::AsUsual,
        })])],
);

static SPELL: CardDef = card(
    "Test Ascend Sorcery",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::SORCERY)
        .keywords(Keywords::ASCEND)
        .abilities(&[Ability::spell().effect(&if_then(
            Condition::Holds(you(), CitysBlessing),
            &gain_life(you(), 1),
        ))])],
);

static GAIN_CHECK: CardDef = card(
    "Test Life Gained This Turn",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::SORCERY)
        .abilities(&[Ability::spell().effect(&if_then(
            Condition::GainedLifeThisTurn(you()),
            &gain_life(you(), 2),
        ))])],
);

static DOUBLE: CardDef = card(
    "Test New Cat Copies",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::SORCERY)
        .abilities(&[Ability::spell().effect(&sequence(&[
            create_tokens(you(), &CAT, 2),
            if_then(
                Condition::Holds(you(), CitysBlessing),
                &for_each_object(
                    permanents_controlled_by(
                        &you(),
                        Filter::All(&[Filter::Token, Filter::EnteredThisTurn]),
                    ),
                    &create_copy(you(), Objects::Each),
                ),
            ),
        ]))])],
)
.creating(&[&CAT]);

static ONE_CAT: CardDef = card(
    "Test One Cat",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::SORCERY)
        .abilities(&[Ability::spell().effect(&create_tokens(you(), &CAT, 1))])],
)
.creating(&[&CAT]);

fn game() -> Game {
    use crate::ability_removal::HUMBLE;
    static CARDS: CardTable = CardTable::new(&[
        &LAND,
        &ASCEND,
        &LEGEND,
        &ZERO,
        &LOCK,
        &SPELL,
        &GAIN_CHECK,
        &DOUBLE,
        &ONE_CAT,
        &HUMBLE,
    ]);
    const DECK: &crate::facade::Decklist = &[
        (30, LAND.name),
        (1, ASCEND.name),
        (2, LEGEND.name),
        (1, ZERO.name),
        (1, LOCK.name),
        (1, SPELL.name),
        (1, GAIN_CHECK.name),
        (1, DOUBLE.name),
        (1, ONE_CAT.name),
        (1, HUMBLE.name),
    ];
    let mut game = Game::with(&CARDS, DECK, Profile::EXACT);
    for player in [game.me, game.them] {
        game.give(player, LAND.name, Zone::Hand);
    }
    game
}

#[test]
fn ascend_counts_stacked_tokens_at_entry_and_copies_only_tokens_from_this_turn() {
    let mut game = game();
    let me = game.me;
    let ascend = game.give(me, ASCEND.name, Zone::Battlefield);
    for _ in 0..6 {
        game.give(me, LAND.name, Zone::Battlefield);
    }
    cast_now(&mut game, me, &ONE_CAT);
    to_next_turn(&mut game);
    assert!(!game.s.holds_designation(me, CitysBlessing));
    cast_now(&mut game, me, &DOUBLE);
    assert!(game.s.holds_designation(me, CitysBlessing));
    assert_eq!(game.s.power(&game.t, ascend), 3);
    let cats = game
        .s
        .in_zone(Zone::Battlefield)
        .filter(|slot| game.s.definition_name(&game.t, slot) == CAT.name);
    assert_eq!(game.s.count_objects(cats), 5);
}

#[test]
fn ascend_precedes_state_based_actions_for_zero_toughness_and_the_legend_rule() {
    for tenth in [&ZERO, &LEGEND] {
        let mut game = game();
        let me = game.me;
        game.give(me, ASCEND.name, Zone::Battlefield);
        for _ in 0..7 {
            game.give(me, LAND.name, Zone::Battlefield);
        }
        game.give(me, LEGEND.name, Zone::Battlefield);
        assert!(!game.s.holds_designation(me, CitysBlessing));
        cast_now(&mut game, me, tenth);
        if game.decide().kind == super::DecisionKind::ChooseObject {
            game.choose(super::Choice(0));
            game.decide();
        }
        assert!(
            game.s.holds_designation(me, CitysBlessing),
            "{}",
            tenth.name
        );
        assert_eq!(game.s.count_objects(game.s.in_zone(Zone::Battlefield)), 9);
    }
}

#[test]
fn ascend_checks_derived_abilities_and_both_players_can_keep_the_blessing() {
    use crate::ability_removal::HUMBLE;
    let mut game = game();
    let (me, them) = (game.me, game.them);
    game.give(me, ASCEND.name, Zone::Battlefield);
    let humble = game.give(them, HUMBLE.name, Zone::Battlefield);
    for _ in 0..9 {
        game.give(me, LAND.name, Zone::Battlefield);
        game.give(them, LAND.name, Zone::Battlefield);
    }
    game.decide();
    assert!(!game.s.holds_designation(me, CitysBlessing));

    // Ascend on the sorcery is outside Humility's effect on creatures.
    cast_now(&mut game, them, &SPELL);
    let life = game.s.player(them).life();
    assert_eq!(life, 21);
    assert!(game.s.holds_designation(them, CitysBlessing));
    assert!(!game.s.holds_designation(me, CitysBlessing));

    game.s
        .move_object(
            &mut game.x.events,
            humble,
            Zone::Graveyard,
            crate::facade::zone::Place::Top,
        )
        .unwrap();
    game.decide();
    assert!(game.s.all_hold(CitysBlessing));
    assert!(game.s.take_designation(me, CitysBlessing).is_none());
    assert!(
        !game
            .s
            .designations_leave(vellum_kernel::PlayerSet::only(me))
            .into_iter()
            .flatten()
            .any(|event| matches!(
                event,
                Event::DesignationTaken {
                    designation: CitysBlessing,
                    ..
                }
            ))
    );
    assert!(game.s.holds_designation(them, CitysBlessing));
}

#[test]
fn ascend_life_fact_counts_lifelink_excludes_prevented_gains_and_expires() {
    for locked in [false, true] {
        let mut game = game();
        let (me, them) = (game.me, game.them);
        let cat = game.give(me, ASCEND.name, Zone::Battlefield);
        if locked {
            game.give(me, LOCK.name, Zone::Battlefield);
        }
        attack(&mut game, &[cat]);
        until_damaged(&mut game, them);
        assert_eq!(game.s.turn_flagged(TurnFlag::LifeGained, me), !locked);
        assert_eq!(game.s.player(me).life(), if locked { 20 } else { 21 });
        game.at(me, super::TurnStep::PostcombatMain);
        let check = game.give(me, GAIN_CHECK.name, Zone::Hand);
        game.pick(super::cast(check));
        super::resolve_all(&mut game);
        assert_eq!(game.s.player(me).life(), if locked { 20 } else { 23 });
        to_next_turn(&mut game);
        assert!(!game.s.turn_flagged(TurnFlag::LifeGained, me));
    }
}
