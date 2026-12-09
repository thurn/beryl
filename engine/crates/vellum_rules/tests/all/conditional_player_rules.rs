//! Casting restrictions that apply during their source's controller's turn.

use vellum_card::effect::build::{gain_life, you};
use vellum_card::{
    Ability, CardDef, Condition, Cost, Face, Filter, Governed, Players, RuleChange, Types, When,
};

use super::LAND;
use super::ability_removal::HUMBLE;
use super::cast::{Game, index_of};
use crate::facade::replacement::event::Sink;
use crate::facade::state::Zone;
use crate::facade::zone::Place;
use crate::facade::{CardTable, Opt, Profile, TurnStep};

static LOCK: CardDef = vellum_card::definition::card(
    "Test Turn Lock",
    &[Face {
        types: Types::CREATURE,
        power: Some(1),
        toughness: Some(3),
        abilities: &[Ability::rule_change(&RuleChange {
            players: Players::EachOpponent,
            what: Governed::CastSpells(Filter::Any),
            when: When::Never,
        })
        .only_if(&Condition::TurnOf(Players::You))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

static INSTANT: CardDef = vellum_card::definition::card(
    "Test Free Instant",
    &[Face {
        types: Types::INSTANT,
        has_mana_cost: true,
        abilities: &[Ability::spell().effect(&gain_life(you(), 1))],
        ..Face::EMPTY
    }],
);

static ARTIFACT: CardDef = vellum_card::definition::card(
    "Test Activated Artifact",
    &[Face {
        types: Types::ARTIFACT,
        abilities: &[Ability::activated(Cost::NONE).effect(&gain_life(you(), 1))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

fn game() -> Game {
    static CARDS: CardTable = CardTable::new(&[&LOCK, &INSTANT, &ARTIFACT, &HUMBLE, &LAND]);
    let deck = &[
        (2, LOCK.name),
        (2, INSTANT.name),
        (2, ARTIFACT.name),
        (2, HUMBLE.name),
        (8, LAND.name),
    ];
    Game::with(&CARDS, deck, Profile::EXACT)
}

#[test]
fn the_casting_lock_recomputes_when_the_turn_changes() {
    let mut g = game();
    g.give(g.me, LOCK.name, Zone::Battlefield);
    let own_instant = g.give(g.me, INSTANT.name, Zone::Hand);
    let instant = g.give(g.them, INSTANT.name, Zone::Hand);
    let artifact = g.give(g.them, ARTIFACT.name, Zone::Battlefield);
    let land = g.give(g.them, LAND.name, Zone::Hand);

    assert!(g.offers_cast(own_instant));
    g.s.board().set_priority(g.them);
    assert!(!g.offers_cast(instant));
    assert!(
        g.current()
            .candidates
            .options()
            .any(|option| { matches!(option, Opt::Activate { slot, .. } if slot == artifact) })
    );

    assert_eq!(g.s.begin_turn().unwrap(), g.them);
    g.s.board().set_step(TurnStep::PrecombatMain);
    g.s.board().set_priority(g.them);
    assert!(g.offers_cast(instant));
    assert!(index_of(&g.current(), Opt::PlayLand(land)).is_some());

    assert_eq!(g.s.begin_turn().unwrap(), g.me);
    g.s.board().set_priority(g.them);
    assert!(!g.offers_cast(instant));
}

#[test]
fn the_casting_lock_ends_when_the_permanent_leaves_or_loses_abilities() {
    let mut g = game();
    let lock = g.give(g.me, LOCK.name, Zone::Battlefield);
    let instant = g.give(g.them, INSTANT.name, Zone::Hand);
    g.s.board().set_priority(g.them);
    assert!(!g.offers_cast(instant));

    let humble = g.give(g.me, HUMBLE.name, Zone::Battlefield);
    assert!(g.offers_cast(instant));
    g.s.move_object(&mut Sink::off(), humble, Zone::Graveyard, Place::Top)
        .unwrap();
    assert!(!g.offers_cast(instant));

    g.s.move_object(&mut Sink::off(), lock, Zone::Graveyard, Place::Top)
        .unwrap();
    assert!(g.offers_cast(instant));
}

#[test]
fn the_casting_lock_renders_like_oracle_text() {
    let text = vellum_card::render::render_ability(&LOCK.faces[0].abilities[0]);
    assert_eq!(text, "Your opponents can't cast spells during your turn.");
}
