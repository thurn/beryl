//! Unearth, embalm and eternalize (see CR 702.84a, CR 702.128a, CR 702.129a), with test-only
//! cards: activated abilities of a card in its owner's graveyard, at sorcery timing. Unearth
//! returns the card with haste, exiles it at the next end step, and exiles it instead of
//! letting it go anywhere else. Embalm and eternalize exile the card as a cost and make a token
//! copy of it with no mana cost that is a Zombie, white for embalm and a black 4/4 for
//! eternalize.

use vellum_card::prelude::*;
use vellum_card::{SubtypeWords, Subtypes};

use super::LAND;
use super::cast::{Game, index_of};
use crate::facade::replacement::event::{self, Reason};
use crate::facade::state::ZoneKey;
use crate::facade::{CardTable, Choice, DecisionKind, Decklist, Opt, Profile, Slot};

/// A green 2/1 Human Shaman with mana cost {2}{G}.
const fn shaman(abilities: &'static [Ability]) -> Face {
    Face {
        types: Types::CREATURE,
        subtypes: SubtypeWords::new(Subtypes::of(&[Subtype::Human, Subtype::Shaman])),
        colors: Colors::GREEN,
        power: Some(2),
        toughness: Some(1),
        abilities,
        ..Face::EMPTY
    }
    .cost(mana("{2}{G}"))
}

/// "When this creature dies, draw a card." "When this creature leaves the battlefield, you gain
/// 1 life." "Unearth {1}".
static DIGGER: CardDef = card(
    "Test Digger",
    &[shaman(&[
        Ability::triggered(&Trigger::DIES).effect(&draw(you(), 1)),
        when_leaves(&gain_life(you(), 1)),
        Ability::unearth(mana("{1}"), 3),
        Ability::unearth_exile(),
    ])],
);

/// "When this creature enters, you gain 2 life." "Eternalize {1}".
static WITNESS: CardDef = card(
    "Test Witness",
    &[Face {
        excepts: &[ETERNALIZED],
        ..shaman(&[
            when_enters(&gain_life(you(), 2)),
            Ability::eternalize(mana("{1}"), 0),
        ])
    }],
);

/// A green 1/1 Cat with "Embalm {1}".
static CAT: CardDef = card(
    "Test Cat",
    &[Face {
        types: Types::CREATURE,
        subtypes: SubtypeWords::new(Subtypes::of(&[Subtype::Cat])),
        colors: Colors::GREEN,
        power: Some(1),
        toughness: Some(1),
        abilities: &[Ability::embalm(mana("{1}"), 0)],
        excepts: &[EMBALMED],
        ..Face::EMPTY
    }
    .cost(mana("{G}"))],
);

static CARDS: CardTable = CardTable::new(&[&LAND, &DIGGER, &WITNESS, &CAT]);
const DECK: &Decklist = &[
    (30, "Test Land"),
    (2, "Test Digger"),
    (2, "Test Witness"),
    (2, "Test Cat"),
];

/// A game in the starting player's precombat main phase, with a land for them to pay with.
/// Each player has a land in hand, so every main phase of theirs is a decision.
fn game() -> Game {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    g.give(g.me, LAND.name, Zone::Battlefield);
    for player in [g.me, g.them] {
        g.give(player, LAND.name, Zone::Hand);
    }
    g
}

/// Whether the open decision offers activating an ability of the card in `slot`.
fn offers_activation(g: &mut Game, slot: Slot) -> bool {
    let d = g.current();
    d.kind == DecisionKind::Priority
        && (0..d.len()).any(|i| {
            matches!(d.candidates.option(Choice(i as u16)), Some(Opt::Activate { slot: s, .. }) if s == slot)
        })
}

/// Activates the graveyard ability of the card in `slot` and pays for it, leaving it on the
/// stack.
fn activate(g: &mut Game, slot: Slot) {
    let d = g.current();
    let activate = (0..d.len() as u16)
        .map(Choice)
        .find(
            |&c| matches!(d.candidates.option(c), Some(Opt::Activate { slot: s, .. }) if s == slot),
        )
        .unwrap_or_else(|| panic!("the ability is not offered in {d:?}"));
    g.choose(activate);
    while g.current().kind != DecisionKind::Priority {
        g.choose(Choice(0));
    }
    assert_eq!(g.s.stack().len(), 1, "the ability is on the stack");
}

/// Resolves everything on the stack and every trigger waiting to go on it.
fn settle(g: &mut Game) {
    loop {
        let d = g.current();
        if g.s.stack().is_empty() && g.s.triggers().is_empty() && d.kind == DecisionKind::Priority {
            return;
        }
        if d.kind == DecisionKind::Priority {
            g.pass_both();
        } else {
            g.choose(Choice(0));
        }
    }
}

/// Unearths the Digger: it returns from the graveyard and the ability has resolved.
fn unearth(g: &mut Game) -> Slot {
    let slot = g.give(g.me, DIGGER.name, Zone::Graveyard);
    activate(g, slot);
    settle(g);
    let digger = permanents_named(g, DIGGER.name);
    assert_eq!(digger.len(), 1, "unearth returned the card");
    digger[0]
}

/// The permanents named `name` on the battlefield.
fn permanents_named(g: &Game, name: &str) -> Vec<Slot> {
    g.s.battlefield()
        .iter()
        .copied()
        .filter(|&slot| g.s.definition_name(&g.t, slot) == name)
        .collect()
}

fn count(g: &Game, zone: Zone) -> u32 {
    g.s.zone(ZoneKey::Of(g.me, zone)).count()
}

/// Moves the permanent in `slot` to `to` as an effect would, then lets what that triggered
/// resolve.
fn send(g: &mut Game, slot: Slot, to: Zone, reason: Reason) {
    event::move_one(&mut g.s, &g.t, &mut g.x.events, slot, to, reason).unwrap();
    settle(g);
}

/// Unearth works only in the graveyard, and only as a sorcery (CR 702.84a: "Activate only as a
/// sorcery").
#[test]
fn unearth_is_activated_only_from_the_graveyard_as_a_sorcery() {
    let mut g = game();
    let in_hand = g.give(g.me, DIGGER.name, Zone::Hand);
    assert!(!offers_activation(&mut g, in_hand));
    let slot = g.give(g.me, DIGGER.name, Zone::Graveyard);
    assert!(offers_activation(&mut g, slot));
    g.at(g.me, TurnStep::BeginningOfCombat);
    assert!(!offers_activation(&mut g, slot));
    let them = g.them;
    g.at(them, TurnStep::PrecombatMain);
    assert_eq!(g.current().kind, DecisionKind::Priority);
    let d = g.current();
    assert!(
        (0..d.len()).all(|i| !matches!(d.candidates.option(Choice(i as u16)), Some(Opt::Activate { slot: s, .. }) if s == slot)),
        "{d:?}"
    );
}

/// The returned creature has haste and is exiled at the beginning of the next end step.
#[test]
fn an_unearthed_creature_has_haste_and_is_exiled_at_the_end_step() {
    let mut g = game();
    let digger = unearth(&mut g);
    assert!(g.s.keywords(&g.t, digger).contains(Keywords::HASTE));
    assert_eq!(g.s.delayed().len(), 1, "the exile waits for the end step");
    let life = g.s.player(g.me).life();
    let turn = g.s.turn().number();
    while !permanents_named(&g, DIGGER.name).is_empty() {
        assert_eq!(g.s.turn().number(), turn, "the turn ended first");
        let d = g.current();
        if d.kind == DecisionKind::Priority {
            g.choose(index_of(&d, Opt::Pass).expect("priority offers passing"));
        } else {
            g.choose(Choice(0));
        }
    }
    settle(&mut g);
    assert_eq!(g.s.turn().step(), TurnStep::End);
    assert_eq!(
        count(&g, Zone::Exile),
        1,
        "exiled, not put into the graveyard"
    );
    assert_eq!(count(&g, Zone::Graveyard), 0);
    assert_eq!(
        g.s.player(g.me).life(),
        life + 1,
        "its leaves trigger still triggered"
    );
}

/// Destroyed, it is exiled instead: its leaves trigger triggers and its dies trigger doesn't.
#[test]
fn an_unearthed_creature_that_would_die_is_exiled_instead() {
    let mut g = game();
    let digger = unearth(&mut g);
    let (life, hand) = (g.s.player(g.me).life(), count(&g, Zone::Hand));
    send(&mut g, digger, Zone::Graveyard, Reason::Destroy);
    assert_eq!(count(&g, Zone::Exile), 1);
    assert_eq!(count(&g, Zone::Graveyard), 0);
    assert_eq!(
        g.s.player(g.me).life(),
        life + 1,
        "its leaves trigger triggered"
    );
    assert_eq!(count(&g, Zone::Hand), hand, "its dies trigger did not");
}

/// Returned to its owner's hand or put into the library, it is exiled instead.
#[test]
fn an_unearthed_creature_that_would_be_bounced_or_tucked_is_exiled_instead() {
    for to in [Zone::Hand, Zone::Library] {
        let mut g = game();
        let digger = unearth(&mut g);
        let before = count(&g, to);
        send(&mut g, digger, to, Reason::Effect);
        assert_eq!(
            count(&g, Zone::Exile),
            1,
            "exiled instead of going to {to:?}"
        );
        assert_eq!(count(&g, to), before);
    }
}

/// Flickered, it returns as a new object (CR 400.7) with neither the replacement nor the
/// delayed exile: it stays at the end step, and dies normally.
#[test]
fn a_flickered_unearthed_creature_is_a_new_object_without_either() {
    let mut g = game();
    let digger = unearth(&mut g);
    send(&mut g, digger, Zone::Exile, Reason::Exile);
    assert_eq!(count(&g, Zone::Exile), 1);
    send(&mut g, digger, Zone::Battlefield, Reason::Effect);
    let digger = permanents_named(&g, DIGGER.name)[0];
    assert!(!g.s.keywords(&g.t, digger).contains(Keywords::HASTE));
    let hand = count(&g, Zone::Hand);
    send(&mut g, digger, Zone::Graveyard, Reason::Destroy);
    assert_eq!(count(&g, Zone::Graveyard), 1, "it died this time");
    assert_eq!(count(&g, Zone::Hand), hand + 1, "and its dies trigger drew");
}

/// Eternalize exiles the card as its cost, so it is gone before the ability resolves, and makes
/// a 4/4 black Zombie Human Shaman token with mana value 0 whose enters trigger triggers.
#[test]
fn eternalize_makes_a_black_4_4_zombie_with_mana_value_0() {
    let mut g = game();
    let slot = g.give(g.me, WITNESS.name, Zone::Graveyard);
    let life = g.s.player(g.me).life();
    activate(&mut g, slot);
    assert_eq!(count(&g, Zone::Exile), 1, "the cost exiled the card");
    assert_eq!(count(&g, Zone::Graveyard), 0);
    settle(&mut g);
    let token = permanents_named(&g, WITNESS.name);
    assert_eq!(token.len(), 1);
    let token = token[0];
    assert!(g.s.object(token).is_token());
    assert_eq!((g.s.power(&g.t, token), g.s.toughness(&g.t, token)), (4, 4));
    assert_eq!(g.s.colors(&g.t, token), Colors::BLACK);
    for subtype in [Subtype::Zombie, Subtype::Human, Subtype::Shaman] {
        assert!(g.s.has_subtype(&g.t, token, subtype), "{subtype:?}");
    }
    assert_eq!(g.s.mana_value(&g.t, token), 0);
    assert_eq!(
        g.s.player(g.me).life(),
        life + 2,
        "its enters trigger resolved"
    );
}

/// Embalm's token is a white Zombie Cat with the printed power and toughness and mana value 0.
#[test]
fn embalm_makes_a_white_zombie_that_keeps_its_power_and_toughness() {
    let mut g = game();
    let slot = g.give(g.me, CAT.name, Zone::Graveyard);
    activate(&mut g, slot);
    settle(&mut g);
    let token = permanents_named(&g, CAT.name);
    assert_eq!(token.len(), 1);
    let token = token[0];
    assert_eq!((g.s.power(&g.t, token), g.s.toughness(&g.t, token)), (1, 1));
    assert_eq!(g.s.colors(&g.t, token), Colors::WHITE);
    assert!(g.s.has_subtype(&g.t, token, Subtype::Zombie));
    assert!(g.s.has_subtype(&g.t, token, Subtype::Cat));
    assert_eq!(g.s.mana_value(&g.t, token), 0);
    assert_eq!(count(&g, Zone::Exile), 1);
}

/// The definition check refuses unearth whose index names an ability that is not unearth's
/// delayed exile.
#[test]
fn unearth_must_name_its_own_delayed_exile() {
    // A literal, since `card` refuses a malformed definition as it builds.
    static WRONG: CardDef = CardDef {
        name: "Test Wrong",
        shape: vellum_card::definition::Shape::Single,
        tokens: &[],
        faces: &[shaman(&[
            Ability::unearth(mana("{1}"), 1),
            Ability::triggered(&Trigger::step(TurnStep::End, Players::EachPlayer).next())
                .effect(&sacrifice(carried_objects_you_control())),
        ])],
    };
    assert!(WRONG.check().is_err());
    assert!(DIGGER.check().is_ok());
    assert!(WITNESS.check().is_ok());
    assert!(CAT.check().is_ok());
}
