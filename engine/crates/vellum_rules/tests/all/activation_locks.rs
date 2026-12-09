//! Rule changes that stop activating the abilities of the permanents a filter accepts, as
//! "Activated abilities of artifacts can't be activated." does, with mana abilities, and
//! "Activated abilities of artifacts and creatures can't be activated unless they're mana
//! abilities." does, without them: what a player is offered at priority, and what they can pay
//! with.

use vellum_card::effect::build::{gain_life, you};
use vellum_card::phrases::tap_and_sacrifice;
use vellum_card::{AbilitySources, Filter, Governed, Players, RuleChange, When};

use super::LAND;
use super::cast::{Game, cast};
use crate::facade::card::{Ability, CardDef, Cost, Face, ManaColor, ManaSet, Types};
use crate::facade::ids::Slot;
use crate::facade::replacement::event::Sink;
use crate::facade::state::Zone;
use crate::facade::zone::Place;
use crate::facade::{CardTable, Choice, DecisionKind, Opt, Profile};

/// "Activated abilities of artifacts can't be activated.", as an enchantment.
static SILENCE: CardDef = vellum_card::definition::card(
    "Test Silence",
    &[Face {
        types: Types::ENCHANTMENT,
        abilities: &[Ability::rule_change(&RuleChange {
            players: Players::EachPlayer,
            what: Governed::ActivateAbilities {
                sources: AbilitySources::Matching(Filter::Types(Types::ARTIFACT)),
                mana_abilities: true,
            },
            when: When::Never,
        })],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

/// "Activated abilities of artifacts and creatures can't be activated unless they're mana
/// abilities.", as an artifact.
static DAMPER: CardDef = vellum_card::definition::card(
    "Test Damper",
    &[Face {
        types: Types::ARTIFACT,
        abilities: &[Ability::rule_change(&RuleChange {
            players: Players::EachPlayer,
            what: Governed::ActivateAbilities {
                sources: AbilitySources::Matching(Filter::Types(
                    Types::ARTIFACT.union(Types::CREATURE),
                )),
                mana_abilities: false,
            },
            when: When::Never,
        })],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

/// "Activated abilities of artifacts your opponents control can't be activated.", as an
/// enchantment: its filter is read for its controller.
static KARN: CardDef = vellum_card::definition::card(
    "Test Opponents' Silence",
    &[Face {
        types: Types::ENCHANTMENT,
        abilities: &[Ability::rule_change(&RuleChange {
            players: Players::EachPlayer,
            what: Governed::ActivateAbilities {
                sources: AbilitySources::Matching(Filter::All(&[
                    Filter::Types(Types::ARTIFACT),
                    Filter::Whose(&Players::EachOpponent),
                ])),
                mana_abilities: true,
            },
            when: When::Never,
        })],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

/// "{T}: Add {W}.", an artifact.
static MOX: CardDef = vellum_card::definition::card(
    "Test Mox",
    &[Face {
        types: Types::ARTIFACT,
        abilities: &[Ability::tap_for_mana(ManaSet::one(ManaColor::White))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

/// "{T}, Sacrifice this artifact: Add {W}."
static PETAL: CardDef = vellum_card::definition::card(
    "Test Petal",
    &[Face {
        types: Types::ARTIFACT,
        abilities: &[Ability::mana(
            tap_and_sacrifice(),
            ManaSet::one(ManaColor::White),
        )],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

/// An artifact land: "{T}: Add {W}."
static VAULT: CardDef = vellum_card::definition::card(
    "Test Vault",
    &[Face {
        types: Types::ARTIFACT.union(Types::LAND),
        abilities: &[Ability::tap_for_mana(ManaSet::one(ManaColor::White))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

/// "{T}: You gain 1 life.", an artifact.
static LAMP: CardDef = vellum_card::definition::card(
    "Test Lamp",
    &[Face {
        types: Types::ARTIFACT,
        abilities: &[Ability::activated(Cost::TAP).effect(&gain_life(you(), 1))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

/// A sorcery for {2}.
static TWO: CardDef = vellum_card::definition::card(
    "Test Two",
    &[Face {
        types: Types::SORCERY,
        cost: vellum_card::mana("{2}"),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

fn game() -> Game {
    static CARDS: CardTable = CardTable::new(&[
        &LAND, &SILENCE, &KARN, &DAMPER, &MOX, &PETAL, &VAULT, &LAMP, &TWO,
    ]);
    let deck = &[
        (20, LAND.name),
        (2, SILENCE.name),
        (2, KARN.name),
        (2, DAMPER.name),
        (2, MOX.name),
        (2, PETAL.name),
        (2, VAULT.name),
        (2, LAMP.name),
        (2, TWO.name),
    ];
    Game::with(&CARDS, deck, Profile::EXACT)
}

/// Brings the layers up to date after the test changed the board directly.
fn refresh(g: &mut Game) {
    crate::facade::continuous::layers::refresh(&mut g.s, &g.t, &mut Sink::default()).unwrap();
}

/// My game with a land and `source` on my battlefield, the {2} sorcery in my hand, and
/// `lock` on the other player's battlefield: their lock stops me too. The sorcery is castable
/// only if `source` makes mana.
fn paying_with(source: &str, lock: &str) -> (Game, Slot, Slot) {
    let mut g = game();
    g.give(g.me, LAND.name, Zone::Battlefield);
    let source = g.give(g.me, source, Zone::Battlefield);
    let two = g.give(g.me, TWO.name, Zone::Hand);
    g.give(g.them, lock, Zone::Battlefield);
    refresh(&mut g);
    (g, source, two)
}

fn offers_activating(g: &mut Game, slot: Slot) -> bool {
    let d = g.current();
    d.kind == DecisionKind::Priority
        && (0..d.len()).any(|i| {
            matches!(
                d.candidates.option(Choice(i as u16)),
                Some(Opt::Activate { slot: s, .. } | Opt::Mana { slot: s, .. }) if s == slot
            )
        })
}

#[test]
fn an_artifacts_mana_ability_cant_pay() {
    let (mut g, _, two) = paying_with(MOX.name, SILENCE.name);
    assert!(!g.offers_cast(two));
}

#[test]
fn an_artifact_that_sacrifices_itself_for_mana_cant_pay() {
    let (mut g, _, two) = paying_with(PETAL.name, SILENCE.name);
    assert!(!g.offers_cast(two));
}

#[test]
fn an_artifact_lands_mana_ability_cant_pay() {
    let (mut g, _, two) = paying_with(VAULT.name, SILENCE.name);
    assert!(!g.offers_cast(two));
}

#[test]
fn an_artifacts_mana_ability_pays_with_no_lock() {
    let (mut g, _, two) = paying_with(MOX.name, LAMP.name);
    assert!(g.offers_cast(two));
}

#[test]
fn a_lands_mana_ability_still_pays() {
    let (mut g, mox, two) = paying_with(MOX.name, SILENCE.name);
    g.give(g.me, LAND.name, Zone::Battlefield);
    refresh(&mut g);
    g.pick(cast(two));
    assert!(!g.s.object(mox).is_tapped());
    assert!(g.s.in_zone(Zone::Stack).contains(two));
}

#[test]
fn an_artifacts_other_ability_cant_be_activated() {
    let mut g = game();
    let lamp = g.give(g.me, LAMP.name, Zone::Battlefield);
    g.give(g.me, LAND.name, Zone::Hand);
    assert!(offers_activating(&mut g, lamp));
    g.give(g.them, SILENCE.name, Zone::Battlefield);
    refresh(&mut g);
    assert!(!offers_activating(&mut g, lamp));
}

#[test]
fn a_lock_without_mana_abilities_leaves_them() {
    let (mut g, mox, two) = paying_with(MOX.name, DAMPER.name);
    assert!(g.offers_cast(two));
    let lamp = g.give(g.me, LAMP.name, Zone::Battlefield);
    refresh(&mut g);
    assert!(!offers_activating(&mut g, lamp));
    g.pick(cast(two));
    assert!(g.s.object(mox).is_tapped());
}

#[test]
fn the_lock_ends_when_its_permanent_leaves() {
    let (mut g, _, two) = paying_with(MOX.name, SILENCE.name);
    let silence =
        *g.s.battlefield()
            .iter()
            .find(|&&slot| g.s.definition_name(&g.t, slot) == SILENCE.name)
            .unwrap();
    g.s.move_object(&mut Sink::off(), silence, Zone::Graveyard, Place::Top)
        .unwrap();
    refresh(&mut g);
    assert!(g.offers_cast(two));
}

#[test]
fn a_lock_read_for_its_controller_stops_only_their_opponents() {
    let (mut g, _, two) = paying_with(MOX.name, KARN.name);
    assert!(!g.offers_cast(two));
    // The other player's own artifact still makes mana for them.
    let mut g2 = game();
    g2.give(g2.me, LAND.name, Zone::Battlefield);
    g2.give(g2.me, MOX.name, Zone::Battlefield);
    let two = g2.give(g2.me, TWO.name, Zone::Hand);
    g2.give(g2.me, KARN.name, Zone::Battlefield);
    refresh(&mut g2);
    assert!(g2.offers_cast(two));
}
