//! Saddle ([`Ability::saddle`]) with test-only creatures: what pays it, how long a permanent
//! stays saddled, and that "attacks while saddled" is asked as the creature attacks.

use vellum_card::prelude::*;
use vellum_kernel::memos::ObjectMarks;

use super::LAND;
use super::cast::Game;
use crate::facade::ids::Slot;
use crate::facade::state::Duration;
use crate::facade::{CardTable, Choice, DecisionKind, Decklist, Opt, Profile};
use vellum_card::ObjectAbility;

/// A 2/2 Mount with "Whenever this creature attacks while saddled, you gain 3 life." and
/// "Saddle 3".
static MOUNT: CardDef = card(
    "Test Mount",
    &[Face {
        types: Types::CREATURE,
        power: Some(2),
        toughness: Some(2),
        abilities: &[
            Ability::triggered(&Trigger::ATTACKS)
                .triggers_while(&Condition::Is(Objects::This, Filter::Saddled))
                .effect(&gain_life(Players::You, 3)),
            Ability::saddle(3),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

/// A vanilla 3/3.
static OX: CardDef = card(
    "Test Ox",
    &[Face {
        types: Types::CREATURE,
        power: Some(3),
        toughness: Some(3),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

/// A vanilla 2/2.
static CALF: CardDef = card(
    "Test Calf",
    &[Face {
        types: Types::CREATURE,
        power: Some(2),
        toughness: Some(2),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

static CARDS: CardTable = CardTable::new(&[&LAND, &MOUNT, &OX, &CALF]);
const DECK: &Decklist = &[
    (30, "Test Land"),
    (2, "Test Mount"),
    (4, "Test Ox"),
    (4, "Test Calf"),
];

/// The saddle ability of the Mount in `slot`.
const fn saddle(slot: Slot) -> Opt {
    Opt::Activate {
        slot,
        ability: ObjectAbility::own(1),
    }
}

fn offers(g: &mut Game, opt: Opt) -> bool {
    let d = g.current();
    d.kind == DecisionKind::Priority
        && (0..d.len()).any(|i| d.candidates.option(Choice(i as u16)) == Some(opt))
}

fn saddled(g: &Game, slot: Slot) -> bool {
    g.s.marks(slot).contains(ObjectMarks::SADDLED)
}

/// Saddles the Mount in `slot` with the creatures in `with`, picked in order where the
/// payment asks, and resolves the ability.
fn saddles(g: &mut Game, mount: Slot, with: &[Slot]) {
    g.pick(saddle(mount));
    for &creature in with {
        let d = g.current();
        if d.kind == DecisionKind::ChooseObject {
            assert_eq!(d.prompt.purpose, Purpose::Saddle, "{d:?}");
            g.pick_object(creature);
        }
    }
    g.pass_both();
}

/// Attacks with `attacker` alone and passes through the attack's triggers to the end of combat.
/// `before_trigger` runs as attackers have been declared.
fn attack(g: &mut Game, attacker: Slot, mut before_trigger: impl FnMut(&mut Game)) {
    let mut declared = false;
    loop {
        let d = g.decide();
        match d.kind {
            DecisionKind::Attacker if !declared => {
                declared = true;
                g.pick(Opt::attack(attacker));
                before_trigger(g);
            }
            DecisionKind::Attacker => g.pick(Opt::Done),
            _ if g.s.turn().step() >= TurnStep::EndOfCombat => return,
            _ => g.choose(Choice(0)),
        }
    }
}

fn game() -> (Game, Slot) {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    let me = g.me;
    let mount = g.give(me, MOUNT.name, Zone::Battlefield);
    (g, mount)
}

#[test]
fn saddle_is_paid_with_exactly_n_power_or_more_and_never_with_less() {
    let (mut g, mount) = game();
    let me = g.me;
    let calf = g.give(me, CALF.name, Zone::Battlefield);
    assert!(
        !offers(&mut g, saddle(mount)),
        "2 power doesn't pay saddle 3"
    );
    let ox = g.give(me, OX.name, Zone::Battlefield);
    assert!(offers(&mut g, saddle(mount)));
    // The Ox alone pays exactly 3; it is the first pick here.
    saddles(&mut g, mount, &[ox]);
    assert!(saddled(&g, mount));
    assert!(
        !g.s.object(calf).is_tapped(),
        "the payment stops once 3 is met"
    );
}

#[test]
fn a_saddled_mount_can_be_saddled_again() {
    let (mut g, mount) = game();
    let me = g.me;
    let first = g.give(me, OX.name, Zone::Battlefield);
    let second = g.give(me, OX.name, Zone::Battlefield);
    saddles(&mut g, mount, &[first]);
    assert!(saddled(&g, mount));
    assert!(offers(&mut g, saddle(mount)));
    saddles(&mut g, mount, &[second]);
    assert!(saddled(&g, mount));
    // The two Oxen are alike, so either may pay first; both are tapped now.
    assert!(g.s.object(first).is_tapped() && g.s.object(second).is_tapped());
}

#[test]
fn saddled_ends_at_end_of_turn_and_as_the_mount_leaves() {
    let (mut g, mount) = game();
    let me = g.me;
    let ox = g.give(me, OX.name, Zone::Battlefield);
    saddles(&mut g, mount, &[ox]);
    assert!(saddled(&g, mount));
    g.s.expire(Duration::EndOfTurn);
    assert!(!saddled(&g, mount));

    g.s.board().set_tapped(ox, false);
    saddles(&mut g, mount, &[ox]);
    assert!(saddled(&g, mount));
    g.s.move_object(
        &mut crate::facade::replacement::event::Sink::off(),
        mount,
        Zone::Hand,
        crate::facade::zone::Place::Top,
    )
    .unwrap();
    assert!(
        !saddled(&g, mount),
        "a new object is not saddled (CR 400.7)"
    );
}

#[test]
fn attacks_while_saddled_triggers_only_if_saddled_as_it_attacks() {
    let (mut g, mount) = game();
    let me = g.me;
    let ox = g.give(me, OX.name, Zone::Battlefield);
    saddles(&mut g, mount, &[ox]);
    attack(&mut g, mount, |_| {});
    assert_eq!(g.s.player(me).life(), 23);

    // Unsaddled as it attacks: becoming saddled once attackers are declared is too late.
    let (mut g, mount) = game();
    let me = g.me;
    attack(&mut g, mount, |g| {
        g.s.mark(mount, ObjectMarks::SADDLED).unwrap();
    });
    assert_eq!(g.s.player(me).life(), 20);
}

#[test]
fn saddle_renders_its_keyword() {
    assert_eq!(
        vellum_card::render::render_face(&MOUNT, vellum_card::FaceIx::FRONT),
        "Whenever this creature attacks while saddled, you gain 3 life.\nSaddle 3"
    );
}
