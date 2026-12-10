//! Role tokens, created attached to a creature, and the state-based action that keeps only a
//! player's newest Role on a permanent; incubate and its double-faced Incubator token; and
//! populate, which copies a creature token.

use vellum_card::definition::Shape;
use vellum_card::prelude::*;
use vellum_card::{KeywordEffect, SubtypeWords};

use super::LAND;
use super::cast::{Game, cast};
use crate::facade::card::ObjectAbility;
use crate::facade::ids::Slot;
use crate::facade::replacement::event::{Reason, move_one};
use crate::facade::{CardTable, DecisionKind, Decklist, Opt, Profile};

/// A colorless Aura Role enchantment token whose enchant ability is the target of `abilities`'
/// first, and whose enchanted creature gets +1/+1, as the Monster Role's does.
const fn role(abilities: &'static [Ability]) -> Face {
    Face {
        types: Types::ENCHANTMENT,
        subtypes: SubtypeWords::new(Subtypes::of(&[Subtype::Aura, Subtype::Role])),
        abilities,
        ..Face::EMPTY
    }
}

static PLUS_ONE: LayerSpec = LayerSpec {
    affected: Objects::AttachedTo,
    condition: None,
    modifications: &[Modification::ModifyPt(1, 1)],
};

static ROLE: CardDef = card(
    "Test Role",
    &[role(&[
        Ability::spell().target(&TargetSpec::creature()),
        Ability::static_ability(&PLUS_ONE),
    ])],
);

static GREEN_CREATURE: TargetSpec =
    TargetSpec::permanent(Filter::All(&[creature(), Filter::Colors(Colors::GREEN)]));

/// A Role that may enchant only a green creature.
static GREEN_ROLE: CardDef = card(
    "Test Green Role",
    &[role(&[
        Ability::spell().target(&GREEN_CREATURE),
        Ability::static_ability(&PLUS_ONE),
    ])],
);

const fn creature_face(power: i8, toughness: i8) -> Face {
    Face {
        types: Types::CREATURE,
        power: Some(power),
        toughness: Some(toughness),
        has_mana_cost: true,
        ..Face::EMPTY
    }
}

static BEAR: CardDef = card("Test Bear", &[creature_face(2, 2)]);
static HEXPROOF: CardDef = card(
    "Test Hexproof",
    &[Face {
        keywords: Keywords::HEXPROOF,
        ..creature_face(2, 2)
    }],
);

const fn sorcery(abilities: &'static [Ability]) -> Face {
    Face {
        types: Types::SORCERY,
        abilities,
        has_mana_cost: true,
        ..Face::EMPTY
    }
}

static ROLE_ON_TARGET: KeywordEffect = KeywordEffect::CreateAttached {
    player: Players::You,
    token: &ROLE,
    to: target(),
};

/// "Target creature gets +2/+0 until end of turn. Create a Role token attached to it.", as
/// Monstrous Rage says.
static RAGE: CardDef = card(
    "Test Rage",
    &[sorcery(&[Ability::spell()
        .target(&TargetSpec::creature())
        .effect(&sequence(&[
            modify(
                target(),
                &[Modification::ModifyPt(2, 0)],
                Duration::EndOfTurn,
            ),
            Effect::Keyword(&ROLE_ON_TARGET),
        ]))])],
)
.creating(&[&ROLE]);

static OPPONENTS_CREATURE: Objects = Objects::All {
    zone: Zone::Battlefield,
    filter: Filter::All(&[creature(), Filter::Whose(&Players::EachOpponent)]),
};

/// "Create a Role token attached to a creature an opponent controls.", which targets nothing.
static ROLE_ON_THEIRS: CardDef = card(
    "Test Role On Theirs",
    &[sorcery(&[Ability::spell().effect(&Effect::Keyword(
        &KeywordEffect::CreateAttached {
            player: Players::You,
            token: &ROLE,
            to: OPPONENTS_CREATURE,
        },
    ))])],
)
.creating(&[&ROLE]);

/// "Create a green-only Role token attached to target creature."
static GREEN_ROLE_ON_TARGET: CardDef = card(
    "Test Green Role On Target",
    &[sorcery(&[Ability::spell()
        .target(&TargetSpec::creature())
        .effect(&Effect::Keyword(
            &KeywordEffect::CreateAttached {
                player: Players::You,
                token: &GREEN_ROLE,
                to: target(),
            },
        ))])],
)
.creating(&[&GREEN_ROLE]);

/// "If an effect would create one or more tokens under your control, it creates twice that
/// many of those tokens instead.", as Parallel Lives says.
static DOUBLER: CardDef = card(
    "Test Doubler",
    &[Face {
        types: Types::ENCHANTMENT,
        abilities: &[Ability::replacing(&Replacement::tokens_created(
            Players::You,
            Rewrite::Multiply(2),
        ))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

/// "Creatures you control get +1/+1."
static ANTHEM: CardDef = card(
    "Test Anthem",
    &[Face {
        types: Types::ENCHANTMENT,
        abilities: &[Ability::static_ability(&LayerSpec {
            affected: Objects::All {
                zone: Zone::Battlefield,
                filter: creature_you_control(),
            },
            condition: None,
            modifications: &[Modification::ModifyPt(1, 1)],
        })],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

/// An Incubator token: an artifact with "{2}: Transform this artifact." whose back is a 0/0
/// Phyrexian artifact creature.
static INCUBATOR: CardDef = card_with_shape(
    "Test Incubator Token",
    Shape::Transforming,
    &[
        Face {
            types: Types::ARTIFACT,
            subtypes: SubtypeWords::new(Subtypes::of(&[Subtype::Incubator])),
            abilities: &[Ability::activated(Cost::mana(ManaCost::generic(2)))
                .effect(&Effect::Transform(Objects::This))],
            ..Face::EMPTY
        },
        Face {
            types: Types::ARTIFACT.union(Types::CREATURE),
            subtypes: SubtypeWords::new(Subtypes::of(&[Subtype::Phyrexian])),
            power: Some(0),
            toughness: Some(0),
            ..Face::EMPTY
        }
        .named("Test Phyrexian Token")
        .for_shape(Shape::Transforming, FaceIx::BACK),
    ],
);

static INCUBATE_X: KeywordEffect = KeywordEffect::Incubate {
    player: Players::You,
    count: Amount::X,
    token: &INCUBATOR,
};

/// "Incubate X." for {X}.
static INCUBATE: CardDef = card(
    "Test Incubate",
    &[sorcery(&[Ability::spell().effect(&Effect::Keyword(&INCUBATE_X))]).cost(mana("{X}"))],
)
.creating(&[&INCUBATOR]);

static BEAR_TOKEN: CardDef = card("Test Bear Token", &[creature_face(2, 2)]);
static OTHER_TOKEN: CardDef = card("Test Other Token", &[creature_face(3, 3)]);

/// "Create a 2/2 Bear token."
static MAKE_BEAR: CardDef = card(
    "Test Make Bear",
    &[sorcery(&[Ability::spell().effect(&create_tokens(
        you(),
        &BEAR_TOKEN,
        1,
    ))])],
)
.creating(&[&BEAR_TOKEN]);

/// "Create a 3/3 token."
static MAKE_OTHER: CardDef = card(
    "Test Make Other",
    &[sorcery(&[Ability::spell().effect(&create_tokens(
        you(),
        &OTHER_TOKEN,
        1,
    ))])],
)
.creating(&[&OTHER_TOKEN]);

/// "Populate."
static POPULATE: CardDef = card(
    "Test Populate",
    &[sorcery(&[Ability::spell().effect(&populate())])],
);

static CARDS: CardTable = CardTable::new(&[
    &LAND,
    &BEAR,
    &HEXPROOF,
    &RAGE,
    &ROLE_ON_THEIRS,
    &GREEN_ROLE_ON_TARGET,
    &DOUBLER,
    &ANTHEM,
    &INCUBATE,
    &MAKE_BEAR,
    &MAKE_OTHER,
    &POPULATE,
]);
const DECK: &Decklist = &[
    (30, "Test Land"),
    (2, "Test Bear"),
    (1, "Test Hexproof"),
    (3, "Test Rage"),
    (1, "Test Role On Theirs"),
    (1, "Test Green Role On Target"),
    (1, "Test Doubler"),
    (1, "Test Anthem"),
    (2, "Test Incubate"),
    (2, "Test Make Bear"),
    (1, "Test Make Other"),
    (3, "Test Populate"),
];

fn game() -> Game {
    Game::with(&CARDS, DECK, Profile::EXACT)
}

/// The player, `mine` or not, casts the card named `name` from their hand, and both players
/// pass so it resolves.
fn cast_by(g: &mut Game, mine: bool, name: &str) {
    let player = if mine { g.me } else { g.them };
    g.main(player);
    let slot = g.give(player, name, Zone::Hand);
    g.pick(cast(slot));
    g.pass_both();
    settle(g);
}

/// Checks and performs state-based actions until none applies, as the game does before a
/// player gets priority.
fn settle(g: &mut Game) {
    while crate::facade::sba::check(&mut g.s, &g.t, &mut g.x.events).unwrap() {}
}

/// The permanents named `name` on the battlefield.
fn named(g: &Game, name: &str) -> Vec<Slot> {
    g.s.battlefield()
        .iter()
        .copied()
        .filter(|&slot| g.s.definition_name(&g.t, slot) == name)
        .collect()
}

fn pt(g: &Game, slot: Slot) -> (i64, i64) {
    (
        g.s.power(&g.t, slot).into(),
        g.s.toughness(&g.t, slot).into(),
    )
}

#[test]
fn a_role_is_created_attached_to_the_creature() {
    let mut g = game();
    let bear = g.give(g.me, BEAR.name, Zone::Battlefield);
    cast_by(&mut g, true, RAGE.name);
    let roles = named(&g, ROLE.name);
    assert_eq!(roles.len(), 1);
    assert_eq!(g.s.object(roles[0]).attached_to(), Some(bear));
    assert!(g.s.object(roles[0]).is_token());
    assert_eq!(pt(&g, bear), (5, 3));
}

#[test]
fn a_second_role_of_the_same_player_puts_the_first_into_the_graveyard() {
    let mut g = game();
    let bear = g.give(g.me, BEAR.name, Zone::Battlefield);
    cast_by(&mut g, true, RAGE.name);
    let first = named(&g, ROLE.name)[0];
    cast_by(&mut g, true, RAGE.name);
    let roles = named(&g, ROLE.name);
    assert_eq!(roles.len(), 1, "only the newer Role stays");
    assert_ne!(roles[0], first, "the older Role is the one that left");
    assert_eq!(g.s.object(roles[0]).attached_to(), Some(bear));
    // Two +2/+0 bonuses and one Role's +1/+1.
    assert_eq!(pt(&g, bear), (7, 3));
}

#[test]
fn roles_of_two_players_on_one_creature_both_stay() {
    let mut g = game();
    let bear = g.give(g.me, BEAR.name, Zone::Battlefield);
    cast_by(&mut g, true, RAGE.name);
    cast_by(&mut g, false, RAGE.name);
    let roles = named(&g, ROLE.name);
    assert_eq!(roles.len(), 2);
    assert!(
        roles
            .iter()
            .all(|&r| g.s.object(r).attached_to() == Some(bear))
    );
    assert_eq!(pt(&g, bear), (8, 4));
}

#[test]
fn a_role_whose_creature_leaves_goes_to_the_graveyard_and_ceases_to_exist() {
    let mut g = game();
    let bear = g.give(g.me, BEAR.name, Zone::Battlefield);
    cast_by(&mut g, true, RAGE.name);
    let role = named(&g, ROLE.name)[0];
    move_one(
        &mut g.s,
        &g.t,
        &mut g.x.events,
        bear,
        Zone::Graveyard,
        Reason::Effect,
    )
    .unwrap();
    settle(&mut g);
    assert!(named(&g, ROLE.name).is_empty());
    assert_ne!(g.s.object(role).zone(), Zone::Battlefield);
    assert_ne!(
        g.s.object(role).zone(),
        Zone::Graveyard,
        "a token in a graveyard ceases to exist"
    );
}

#[test]
fn a_role_attaches_to_a_hexproof_creature_without_targeting_it() {
    let mut g = game();
    let theirs = g.give(g.them, HEXPROOF.name, Zone::Battlefield);
    cast_by(&mut g, true, ROLE_ON_THEIRS.name);
    let roles = named(&g, ROLE.name);
    assert_eq!(roles.len(), 1);
    assert_eq!(g.s.object(roles[0]).attached_to(), Some(theirs));
    assert_eq!(g.s.controller(roles[0]), g.me);
    assert_eq!(pt(&g, theirs), (3, 3));
}

#[test]
fn a_role_is_not_created_on_a_creature_it_cannot_enchant() {
    let mut g = game();
    let bear = g.give(g.me, BEAR.name, Zone::Battlefield);
    cast_by(&mut g, true, GREEN_ROLE_ON_TARGET.name);
    assert!(named(&g, GREEN_ROLE.name).is_empty());
    assert_eq!(pt(&g, bear), (2, 2));
}

#[test]
fn a_rage_whose_target_is_gone_creates_no_role() {
    let mut g = game();
    let bear = g.give(g.me, BEAR.name, Zone::Battlefield);
    g.main(g.me);
    let rage = g.give(g.me, RAGE.name, Zone::Hand);
    g.pick(cast(rage));
    move_one(
        &mut g.s,
        &g.t,
        &mut g.x.events,
        bear,
        Zone::Graveyard,
        Reason::Effect,
    )
    .unwrap();
    g.pass_both();
    assert!(named(&g, ROLE.name).is_empty());
}

/// The player chooses which to keep, as Monstrous Rage's rulings say. Two identical Roles are
/// interchangeable answers, which the engine offers as one, so nothing is asked here.
#[test]
fn of_two_roles_created_at_once_the_player_keeps_one() {
    let mut g = game();
    g.give(g.me, DOUBLER.name, Zone::Battlefield);
    let bear = g.give(g.me, BEAR.name, Zone::Battlefield);
    g.main(g.me);
    let rage = g.give(g.me, RAGE.name, Zone::Hand);
    g.pick(cast(rage));
    g.pass_both();
    let made = named(&g, ROLE.name);
    assert_eq!(made.len(), 2, "the doubler made two Roles");
    assert!(
        made.iter()
            .all(|&r| g.s.object(r).attached_to() == Some(bear))
    );
    settle(&mut g);
    assert_eq!(named(&g, ROLE.name).len(), 1);
    assert_eq!(pt(&g, bear), (5, 3));
}

fn incubator(g: &Game) -> Slot {
    *named(g, INCUBATOR.name)
        .first()
        .expect("an Incubator on the battlefield")
}

/// Incubates X with X lands untapped beside two to transform it later.
fn incubate(g: &mut Game, x: u8) -> Slot {
    for _ in 0..x {
        g.give(g.me, LAND.name, Zone::Battlefield);
    }
    g.main(g.me);
    let slot = g.give(g.me, INCUBATE.name, Zone::Hand);
    g.pick(cast(slot));
    while g.current().kind != DecisionKind::Priority {
        let d = g.decide();
        // X is the largest the lands can pay, then each land pays.
        g.choose(crate::facade::Choice((d.len() - 1) as u16));
    }
    g.pass_both();
    incubator(g)
}

fn transform(g: &mut Game, slot: Slot) {
    g.give(g.me, LAND.name, Zone::Battlefield);
    g.give(g.me, LAND.name, Zone::Battlefield);
    g.pick(Opt::Activate {
        slot,
        ability: ObjectAbility::own(0),
    });
    while g.current().kind != DecisionKind::Priority {
        g.choose(crate::facade::Choice(0));
    }
    g.pass_both();
    settle(g);
}

#[test]
fn incubate_creates_an_incubator_with_counters_that_it_keeps_as_it_transforms() {
    let mut g = game();
    let token = incubate(&mut g, 2);
    assert_eq!(g.s.counters_of(token, CounterKind::PlusOne), 2);
    assert!(!g.s.types(&g.t, token).contains(Types::CREATURE));
    transform(&mut g, token);
    assert_eq!(g.s.object(token).face(), FaceIx::BACK);
    assert!(g.s.types(&g.t, token).contains(Types::CREATURE));
    assert_eq!(g.s.counters_of(token, CounterKind::PlusOne), 2);
    assert_eq!(pt(&g, token), (2, 2));
}

#[test]
fn incubate_zero_creates_an_incubator_that_transforms_into_a_phyrexian_that_dies() {
    let mut g = game();
    let token = incubate(&mut g, 0);
    assert_eq!(g.s.counters_of(token, CounterKind::PlusOne), 0);
    transform(&mut g, token);
    assert!(named(&g, INCUBATOR.name).is_empty(), "a 0/0 Phyrexian dies");
}

#[test]
fn populate_with_no_creature_token_creates_nothing() {
    let mut g = game();
    g.give(g.me, BEAR.name, Zone::Battlefield);
    cast_by(&mut g, true, POPULATE.name);
    assert_eq!(g.current().kind, DecisionKind::Priority);
    assert_eq!(g.s.battlefield().len(), 1);
}

#[test]
fn populate_copies_the_one_creature_token_without_asking() {
    let mut g = game();
    cast_by(&mut g, true, MAKE_BEAR.name);
    cast_by(&mut g, true, POPULATE.name);
    assert_eq!(named(&g, BEAR_TOKEN.name).len(), 2);
}

#[test]
fn populate_asks_which_of_two_creature_tokens_to_copy() {
    let mut g = game();
    cast_by(&mut g, true, MAKE_BEAR.name);
    cast_by(&mut g, true, MAKE_OTHER.name);
    let other = named(&g, OTHER_TOKEN.name)[0];
    g.main(g.me);
    let slot = g.give(g.me, POPULATE.name, Zone::Hand);
    g.pick(cast(slot));
    g.pass_both();
    let d = g.decide();
    assert_eq!(d.kind, DecisionKind::ChooseObject);
    assert_eq!(d.len(), 2);
    g.pick_object(other);
    assert_eq!(named(&g, OTHER_TOKEN.name).len(), 2);
    assert_eq!(named(&g, BEAR_TOKEN.name).len(), 1);
}

#[test]
fn populate_copies_a_token_that_is_itself_a_copy() {
    let mut g = game();
    cast_by(&mut g, true, MAKE_BEAR.name);
    cast_by(&mut g, true, POPULATE.name);
    // Both Bears are creature tokens with the same copiable values, so nothing distinguishes
    // the choice.
    cast_by(&mut g, true, POPULATE.name);
    while g.current().kind == DecisionKind::ChooseObject {
        g.choose(crate::facade::Choice(0));
    }
    let bears = named(&g, BEAR_TOKEN.name);
    assert_eq!(bears.len(), 3);
    assert!(bears.iter().all(|&bear| pt(&g, bear) == (2, 2)));
}

#[test]
fn populate_copies_a_transformed_phyrexian_with_its_back_face_up() {
    let mut g = game();
    g.give(g.me, ANTHEM.name, Zone::Battlefield);
    let token = incubate(&mut g, 2);
    transform(&mut g, token);
    cast_by(&mut g, true, POPULATE.name);
    let phyrexians = named(&g, INCUBATOR.name);
    assert_eq!(phyrexians.len(), 2);
    let copy = *phyrexians.iter().find(|&&slot| slot != token).unwrap();
    assert_eq!(g.s.object(copy).face(), FaceIx::BACK);
    // The copy has no counters: the anthem's +1/+1 alone.
    assert_eq!(g.s.counters_of(copy, CounterKind::PlusOne), 0);
    assert_eq!(pt(&g, copy), (1, 1));
}
