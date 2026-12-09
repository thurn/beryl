//! Encore (see CR 702.141a), with test-only cards: from its owner's graveyard, at sorcery
//! timing, the card is exiled and a hasty token copy is made for each opponent, which must attack
//! that opponent this turn if able and is sacrificed at the beginning of the next end step. Also
//! the keywords that only matter in Commander (see CR 702.124), which do nothing in a game of
//! two, and partner with's enters trigger.

use vellum_card::prelude::*;

use super::LAND;
use super::cast::{Game, index_of};
use crate::facade::state::ZoneKey;
use crate::facade::{CardTable, Choice, Decision, DecisionKind, Decklist, Opt, Profile, Slot};

const fn creature(power: i8, toughness: i8) -> Face {
    Face {
        types: Types::CREATURE,
        power: Some(power),
        toughness: Some(toughness),
        ..Face::EMPTY
    }
}

static ENCORE: Effect = for_each_player(each_opponent(), &sequence(&Ability::encore_steps(2)));

/// A 2/2 with "When this creature dies, draw a card." and "Encore {2}", as Trove Tracker.
static TRACKER: CardDef = card(
    "Test Tracker",
    &[Face {
        abilities: &[
            Ability::triggered(&Trigger::DIES).effect(&draw(you(), 1)),
            Ability::encore(mana("{2}"), &ENCORE),
            Ability::encore_sacrifice(),
        ],
        ..creature(2, 2)
    }
    .cost(mana("{2}"))],
);

static BEAR: CardDef = card("Test Bear", &[creature(2, 2).cost(mana("{1}"))]);

static WALKER: CardDef = card(
    "Test Walker",
    &[Face {
        types: Types::PLANESWALKER,
        loyalty: Some(3),
        ..Face::EMPTY
    }],
);

/// A creature with every commander keyword and nothing else: a vanilla 2/2 in a game of two.
static PARTNER: CardDef = card(
    "Test Partner",
    &[Face {
        abilities: &[
            Ability::commander_keyword(CommanderKeyword::Partner),
            Ability::commander_keyword(CommanderKeyword::PartnerVariant("Character select")),
            Ability::commander_keyword(CommanderKeyword::ChooseABackground),
            Ability::commander_keyword(CommanderKeyword::DoctorsCompanion),
            Ability::commander_keyword(CommanderKeyword::FriendsForever),
        ],
        ..creature(2, 2)
    }
    .cost(mana("{1}"))],
);

/// "Partner with Test Bear (When this creature enters, target player may put Test into their
/// hand from their library, then shuffle.)"
static FRIEND: CardDef = card(
    "Test Friend",
    &[Face {
        abilities: &[
            Ability::commander_keyword(CommanderKeyword::PartnerWith("Test Bear")),
            partner_with_trigger(&may(target_player(), &partner_with_search("Test Bear"))),
        ],
        ..creature(1, 1)
    }
    .cost(mana("{1}"))],
);

static CARDS: CardTable = CardTable::new(&[&LAND, &TRACKER, &BEAR, &WALKER, &PARTNER, &FRIEND]);
const DECK: &Decklist = &[
    (30, "Test Land"),
    (2, "Test Tracker"),
    (2, "Test Bear"),
    (1, "Test Walker"),
    (1, "Test Partner"),
    (1, "Test Friend"),
];

fn game() -> Game {
    Game::with(&CARDS, DECK, Profile::EXACT)
}

/// Whether the open decision offers activating an ability of the card in `slot`.
fn offers_activation(g: &mut Game, slot: Slot) -> bool {
    let d = g.current();
    d.kind == DecisionKind::Priority
        && (0..d.len()).any(|i| {
            matches!(d.candidates.option(Choice(i as u16)), Some(Opt::Activate { slot: s, .. }) if s == slot)
        })
}

/// `g.me`'s Tracker in their graveyard with two lands to pay for encore.
fn tracker_in_graveyard(g: &mut Game) -> Slot {
    for _ in 0..2 {
        g.give(g.me, LAND.name, Zone::Battlefield);
    }
    g.give(g.me, TRACKER.name, Zone::Graveyard)
}

/// Activates encore of the card in `slot`, pays for it with the lands and lets it resolve.
/// The tokens it made.
fn encore(g: &mut Game, slot: Slot) -> Vec<Slot> {
    let d = g.current();
    let activate = (0..d.len() as u16)
        .map(Choice)
        .find(
            |&c| matches!(d.candidates.option(c), Some(Opt::Activate { slot: s, .. }) if s == slot),
        )
        .unwrap_or_else(|| panic!("encore is not offered in {d:?}"));
    g.choose(activate);
    // Pay the mana, answering each payment question with its first choice.
    while g.current().kind != DecisionKind::Priority {
        g.choose(Choice(0));
    }
    assert_eq!(g.s.stack().len(), 1, "encore is on the stack");
    g.pass_both();
    tokens(g)
}

/// The Tracker tokens on the battlefield.
fn tokens(g: &Game) -> Vec<Slot> {
    g.s.battlefield()
        .iter()
        .copied()
        .filter(|&slot| {
            g.s.definition_name(&g.t, slot) == TRACKER.name && g.s.object(slot).is_token()
        })
        .collect()
}

/// Passes priority until `stop` accepts the game and its open decision, within this turn.
fn pass_until(g: &mut Game, stop: impl Fn(&Game, &Decision) -> bool) -> Decision {
    let turn = g.s.turn().number();
    loop {
        assert_eq!(g.s.turn().number(), turn, "the turn ended first");
        let d = g.current();
        if stop(g, &d) {
            return d;
        }
        assert_eq!(d.kind, DecisionKind::Priority, "{d:?}");
        let pass = index_of(&d, Opt::Pass).expect("priority offers passing");
        g.choose(pass);
    }
}

fn hand(g: &Game) -> u32 {
    g.s.zone(ZoneKey::Of(g.me, Zone::Hand)).count()
}

/// Encore works only in the graveyard ([CR 702.141a]: "Encore is an activated ability that
/// functions while the card with encore is in a graveyard"), and only as a sorcery.
///
/// [CR 702.141a]: https://yawgatog.com/resources/magic-rules/#R702141a
#[test]
fn encore_is_activated_only_from_the_graveyard_as_a_sorcery() {
    let mut g = game();
    for _ in 0..2 {
        g.give(g.me, LAND.name, Zone::Battlefield);
    }
    let on_battlefield = g.give(g.me, TRACKER.name, Zone::Battlefield);
    let in_hand = g.give(g.me, TRACKER.name, Zone::Hand);
    assert!(!offers_activation(&mut g, on_battlefield));
    assert!(!offers_activation(&mut g, in_hand));

    let mut g = game();
    let slot = tracker_in_graveyard(&mut g);
    assert!(offers_activation(&mut g, slot));
    // Not in combat, nor in the opponent's turn.
    g.at(g.me, TurnStep::BeginningOfCombat);
    assert!(!offers_activation(&mut g, slot));
    let them = g.them;
    g.at(them, TurnStep::PrecombatMain);
    let d = g.current();
    assert!(
        (0..d.len()).all(|i| !matches!(d.candidates.option(Choice(i as u16)), Some(Opt::Activate { slot: s, .. }) if s == slot)),
        "{d:?}"
    );
}

/// The card is exiled to pay the cost, and one hasty copy is made for the one opponent.
#[test]
fn encore_exiles_the_card_and_makes_a_hasty_copy() {
    let mut g = game();
    let slot = tracker_in_graveyard(&mut g);
    let made = encore(&mut g, slot);
    assert_eq!(made.len(), 1, "one copy for the one opponent");
    assert_eq!(g.s.zone(ZoneKey::Of(g.me, Zone::Exile)).count(), 1);
    assert!(g.s.keywords(&g.t, made[0]).contains(Keywords::HASTE));
    assert_eq!(g.s.controller(made[0]), g.me);
}

/// The copy must attack the opponent: the declaration may not stop before it attacks, and it
/// may not attack the opponent's planeswalker instead ([CR 508.1d]), while another creature
/// may stay home.
///
/// [CR 508.1d]: https://yawgatog.com/resources/magic-rules/#R5081d
#[test]
fn the_copy_must_attack_the_opponent_and_not_a_planeswalker() {
    let mut g = game();
    let bear = g.give(g.me, BEAR.name, Zone::Battlefield);
    g.give(g.them, WALKER.name, Zone::Battlefield);
    let slot = tracker_in_graveyard(&mut g);
    let token = encore(&mut g, slot)[0];
    let d = pass_until(&mut g, |_, d| d.kind == DecisionKind::Attacker);
    assert!(
        index_of(&d, Opt::Done).is_none(),
        "the copy must attack: {d:?}"
    );
    assert!(index_of(&d, Opt::attack(bear)).is_some());
    g.pick(Opt::attack(token));
    // Its one legal target is the opponent, so it is not asked; the walker is not offered.
    let d = g.current();
    if d.kind == DecisionKind::AttackTarget {
        assert_eq!(d.len(), 1, "only the opponent: {d:?}");
        assert!(index_of(&d, Opt::Defender(None)).is_some());
        g.choose(Choice(0));
    }
    let d = g.current();
    assert_eq!(d.kind, DecisionKind::Attacker);
    assert!(
        index_of(&d, Opt::Done).is_some(),
        "the Bear may stay home: {d:?}"
    );
}

/// A copy that can't attack, here because it is tapped, is not forced to (the ruling: "If one
/// of the tokens can't attack for any reason (such as being tapped), then it doesn't attack").
#[test]
fn a_tapped_copy_is_not_forced_to_attack() {
    let mut g = game();
    g.give(g.me, BEAR.name, Zone::Battlefield);
    let slot = tracker_in_graveyard(&mut g);
    let token = encore(&mut g, slot)[0];
    g.s.board().set_tapped(token, true);
    let d = pass_until(&mut g, |_, d| d.kind == DecisionKind::Attacker);
    assert!(index_of(&d, Opt::Done).is_some(), "{d:?}");
    assert!(index_of(&d, Opt::attack(token)).is_none());
}

/// The copies are sacrificed at the beginning of this turn's end step, and the copy's own dies
/// trigger draws a card as it is sacrificed.
#[test]
fn the_copy_is_sacrificed_at_the_end_step_and_its_dies_trigger_draws() {
    let mut g = game();
    let slot = tracker_in_graveyard(&mut g);
    let token = encore(&mut g, slot)[0];
    let before = hand(&g);
    let _ = token;
    // Attacking is the copy's one legal declaration, so it is made without asking.
    pass_until(&mut g, |g, _| {
        tokens(g).is_empty() && g.s.stack().is_empty()
    });
    assert_eq!(
        g.s.turn().step(),
        TurnStep::End,
        "sacrificed in the end step"
    );
    assert_eq!(g.s.player(g.them).life(), 18, "the copy attacked");
    assert_eq!(hand(&g), before + 1, "its dies trigger drew a card");
    assert_eq!(g.s.turn().active(), g.me, "in this turn's end step");
}

/// A copy made in the second main phase, after combat, is sacrificed at this turn's end step
/// too, and nothing makes it attack.
#[test]
fn a_copy_made_after_combat_is_sacrificed_at_this_turns_end_step() {
    let mut g = game();
    let slot = tracker_in_graveyard(&mut g);
    g.at(g.me, TurnStep::PostcombatMain);
    assert_eq!(encore(&mut g, slot).len(), 1);
    pass_until(&mut g, |g, _| {
        tokens(g).is_empty() && g.s.stack().is_empty()
    });
    assert_eq!(
        g.s.turn().step(),
        TurnStep::End,
        "sacrificed in the end step"
    );
    assert_eq!(g.s.turn().active(), g.me);
}

/// A creature whose only abilities are commander keywords is a vanilla creature in a game of
/// two (see CR 702.124a: they "function before the game begins").
#[test]
fn commander_keywords_alone_make_a_vanilla_creature() {
    let mut g = game();
    g.give(g.me, LAND.name, Zone::Battlefield);
    let slot = g.give(g.me, PARTNER.name, Zone::Hand);
    g.pick(Opt::Cast {
        slot,
        face: FaceIx::FRONT,
        costs: Castings::NONE,
    });
    while g.current().kind != DecisionKind::Priority {
        g.choose(Choice(0));
    }
    g.pass_both();
    assert_eq!(g.s.object(slot).zone(), Zone::Battlefield);
    assert!(g.s.stack().is_empty(), "nothing triggered");
    assert!(!offers_activation(&mut g, slot));
}

/// Partner with's enters trigger (see CR 702.124j): the target player may put the named card
/// into their hand from their library.
#[test]
fn partner_with_lets_the_target_player_find_the_named_card() {
    let mut g = game();
    g.give(g.me, LAND.name, Zone::Battlefield);
    let slot = g.give(g.me, FRIEND.name, Zone::Hand);
    g.pick(Opt::Cast {
        slot,
        face: FaceIx::FRONT,
        costs: Castings::NONE,
    });
    while g.current().kind != DecisionKind::Priority {
        g.choose(Choice(0));
    }
    g.pass_both();
    // The trigger targets a player: its controller picks themself.
    let d = g.current();
    assert_eq!(d.kind, DecisionKind::Target, "{d:?}");
    g.pick(Opt::Player(g.me));
    g.pass_both();
    // Yes to the "may", then a Bear in the library.
    let d = g.current();
    assert_eq!(d.kind, DecisionKind::YesNo, "{d:?}");
    g.pick(Opt::Yes);
    let d = g.current();
    let bear = (0..d.len() as u16)
        .map(Choice)
        .find(|&c| matches!(d.candidates.option(c), Some(Opt::Object(_))))
        .unwrap_or_else(|| panic!("no Bear offered in {d:?}"));
    g.choose(bear);
    while g.current().kind != DecisionKind::Priority {
        g.choose(Choice(0));
    }
    let bears = crate::fixture_slots(g.s.zone(ZoneKey::Of(g.me, Zone::Hand)))
        .into_iter()
        .filter(|&slot| g.s.definition_name(&g.t, slot) == BEAR.name)
        .count();
    assert_eq!(bears, 1, "the Bear was put into its hand");
}
