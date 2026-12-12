//! A planeswalker that becomes a creature, with test-only cards. "During your turn, as long as
//! this has one or more loyalty counters on it, it's a 3/4 creature" sets its card type
//! ([CR 205.1a]): "Some effects set an object's card type. In most such cases, the new card
//! type(s) replaces any existing card types." While that applies it is a creature and no planeswalker,
//! so damage dealt to it is marked on it and removes no loyalty ([CR 120.3]), and an effect
//! that looks for a planeswalker does not find it. A permanent whose types were added to is
//! both, and takes both results of damage.
//!
//! [CR 205.1a]: https://yawgatog.com/resources/magic-rules/#R2051a
//! [CR 120.3]: https://yawgatog.com/resources/magic-rules/#R1203

use vellum_card::effect::build::{
    deal_damage_to_any_target, destroy as destroy_it, gain_life, modify, target, you,
};
use vellum_card::{
    Amount, Comparison, Condition, CounterKind, Duration, LayerSpec, Modification, TargetSpec,
};
use vellum_kernel::format::Format;

use super::{BEAR, Game, options, stop_at_turn};
use crate::facade::card::{
    Ability, CardDef, Castings, Face, FaceIx, ObjectAbility, Objects, Players, Types,
};
use crate::facade::filter::Filter;
use crate::facade::ids::{Seat, Slot};
use crate::facade::state::{Zone, ZoneKey};
use crate::facade::zone::Place;
use crate::facade::{CardTable, DecisionKind, Decklist, GameTable, Opt, TurnStep};

/// "During your turn, as long as this has one or more loyalty counters on it, it's a 3/4
/// creature." The shape of Kaito, Bane of Nightmares's static ability.
static SHIFTING: LayerSpec = LayerSpec {
    affected: Objects::This,
    condition: Some(Condition::All(&[
        Condition::TurnOf(Players::You),
        Condition::Compare(
            Amount::Counters(Objects::This, CounterKind::Loyalty),
            Comparison::AtLeast,
            Amount::Fixed(1),
        ),
    ])),
    modifications: &[
        Modification::SetTypes(Types::CREATURE),
        Modification::SetBasePt(&Amount::Fixed(3), &Amount::Fixed(4)),
    ],
};

/// A planeswalker with loyalty 4 that is a 3/4 creature during its controller's turn.
/// "+1: You gain 1 life. −4: You gain 1 life."
static SHIFTER: CardDef = CardDef {
    name: "Shifter",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::PLANESWALKER,
        loyalty: Some(4),
        abilities: &[
            Ability::static_ability(&SHIFTING),
            Ability::loyalty(1).effect(&gain_life(you(), 1)),
            Ability::loyalty(-4).effect(&gain_life(you(), 1)),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// "This is a 4/4 creature that's still a planeswalker": its types are added to.
static STILL_A_PLANESWALKER: LayerSpec = LayerSpec {
    affected: Objects::This,
    condition: None,
    modifications: &[
        Modification::AddTypes(Types::CREATURE),
        Modification::SetBasePt(&Amount::Fixed(4), &Amount::Fixed(4)),
    ],
};

/// A planeswalker with loyalty 4 that is always a 4/4 creature too.
static AVATAR: CardDef = CardDef {
    name: "Avatar",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::PLANESWALKER,
        loyalty: Some(4),
        abilities: &[Ability::static_ability(&STILL_A_PLANESWALKER)],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// "Bolt deals 2 damage to any target", for no mana.
static BOLT: CardDef = CardDef {
    name: "Bolt",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::INSTANT,
        abilities: &[Ability::spell()
            .targeting(&[TargetSpec::any_target()])
            .effect(&deal_damage_to_any_target(2))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// "Destroy target planeswalker", for no mana.
static BANE: CardDef = CardDef {
    name: "Bane",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::INSTANT,
        abilities: &[Ability::spell()
            .targeting(&[TargetSpec::permanent(Filter::Types(Types::PLANESWALKER))])
            .effect(&destroy_it(target()))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// "Gain control of target permanent", for no mana.
static STEAL: CardDef = CardDef {
    name: "Steal",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::INSTANT,
        abilities: &[Ability::spell()
            .targeting(&[TargetSpec::permanent(Filter::Any)])
            .effect(&modify(
                target(),
                &[Modification::Control],
                Duration::Indefinite,
            ))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// "As long as you have 21 or more life, this is a 1/1 artifact creature": a condition on
/// "your" life total.
static WHILE_HEALTHY: LayerSpec = LayerSpec {
    affected: Objects::This,
    condition: Some(Condition::Compare(
        Amount::Life(Players::You),
        Comparison::AtLeast,
        Amount::Fixed(21),
    )),
    modifications: &[
        Modification::AddTypes(Types::CREATURE),
        Modification::SetBasePt(&Amount::Fixed(1), &Amount::Fixed(1)),
    ],
};

/// An artifact that is a 1/1 creature while its controller has 21 or more life.
static IDOL: CardDef = CardDef {
    name: "Idol",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::ARTIFACT,
        abilities: &[Ability::static_ability(&WHILE_HEALTHY)],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static CARDS: CardTable = CardTable::new(&[&SHIFTER, &AVATAR, &BOLT, &BANE, &BEAR, &STEAL, &IDOL]);
const DECK: &Decklist = &[
    (4, "Shifter"),
    (4, "Avatar"),
    (12, "Bolt"),
    (8, "Bane"),
    (12, "Bear"),
    (4, "Steal"),
    (4, "Idol"),
];

/// A game at the attacking player's first precombat main phase, with empty hands, so that
/// no instant in a hand adds a stop, and `name` of theirs on the battlefield since the turn
/// began. Returns the game and that permanent.
fn game_with(name: &str) -> (Game, Slot) {
    let t = GameTable::new(Format::CONSTRUCTED, &CARDS, [DECK, DECK]).unwrap();
    let mut g = Game::with_table(t, 1);
    for player in [Seat::P0, Seat::P1] {
        let hand = g.s.zone(ZoneKey::Of(player, Zone::Hand));
        for slot in crate::fixture_slots(hand) {
            g.s.move_object(
                &mut crate::facade::replacement::event::Sink::off(),
                slot,
                Zone::Library,
                Place::Bottom,
            )
            .unwrap();
        }
    }
    let permanent = g.put(g.attacker, name);
    stop_at_turn(&mut g, 1, TurnStep::PrecombatMain);
    (g, permanent)
}

/// [`game_with`] a Shifter.
fn shifting() -> (Game, Slot) {
    game_with("Shifter")
}

fn types(g: &Game, slot: Slot) -> Types {
    g.s.derived(slot).types
}

fn loyalty(g: &Game, slot: Slot) -> u8 {
    g.s.counters_of(slot, CounterKind::Loyalty)
}

/// Puts a card of `player`'s named `name` into their hand.
fn to_hand(g: &mut Game, player: Seat, name: &str) -> Slot {
    let slot = g.cards(player, name)[0];
    g.s.move_object(
        &mut crate::facade::replacement::event::Sink::off(),
        slot,
        Zone::Hand,
        Place::Top,
    )
    .unwrap();
    slot
}

fn cast(slot: Slot) -> Opt {
    Opt::Cast {
        slot,
        face: FaceIx::FRONT,
        costs: Castings::NONE,
    }
}

/// Whether the priority decision of the player who has priority offers casting `slot`.
fn offers(g: &mut Game, slot: Slot) -> bool {
    let d = g.expect(DecisionKind::Priority);
    options(&d).contains(&cast(slot))
}

/// The player with priority casts a Bolt from their hand at `at`, and both pass until it has
/// resolved. The game then goes on to its next stop.
fn bolt(g: &mut Game, caster: Seat, at: Slot) {
    let bolt = to_hand(g, caster, "Bolt");
    g.pick(DecisionKind::Priority, cast(bolt));
    g.pick(DecisionKind::Target, Opt::Object(at));
    while g.s.object(bolt).zone() == Zone::Stack {
        g.pick(DecisionKind::Priority, Opt::Pass);
    }
}

/// The player with priority casts a Steal from their hand at `at`, and both pass until it has
/// resolved: the caster controls `at` from then on.
fn steal(g: &mut Game, caster: Seat, at: Slot) {
    let steal = to_hand(g, caster, "Steal");
    g.pick(DecisionKind::Priority, cast(steal));
    // With one permanent on the battlefield, the only legal target is chosen with no decision.
    if g.decide().kind == DecisionKind::Target {
        g.pick(DecisionKind::Target, Opt::Object(at));
    }
    while g.s.object(steal).zone() == Zone::Stack {
        g.pick(DecisionKind::Priority, Opt::Pass);
    }
    assert_eq!(g.s.controller(at), caster);
}

/// The player with priority activates loyalty ability `index` of `walker`, and both pass until
/// it has resolved. The game then goes on to its next stop.
fn activate(g: &mut Game, walker: Slot, index: u8) {
    g.pick(
        DecisionKind::Priority,
        Opt::Activate {
            slot: walker,
            ability: ObjectAbility::own(index),
        },
    );
    while !g.s.stack().is_empty() {
        g.pick(DecisionKind::Priority, Opt::Pass);
    }
}

/// Plays on, passing priority and declaring no attackers, to the active player's first
/// priority in the precombat main phase of `turn`.
fn to_main(g: &mut Game, turn: u16) {
    g.s.set_profile(crate::facade::Profile {
        breakpoint: Some(crate::facade::profile::Breakpoint {
            turn,
            step: TurnStep::PrecombatMain,
        }),
        ..crate::facade::Profile::EXACT
    });
    loop {
        let d = g.decide();
        if (g.s.turn().number(), g.s.turn().step()) == (turn, TurnStep::PrecombatMain)
            && d.kind == DecisionKind::Priority
        {
            return;
        }
        let pass = if d.kind == DecisionKind::Attacker {
            Opt::Done
        } else {
            Opt::Pass
        };
        g.pick(d.kind, pass);
    }
}

#[test]
fn on_its_controllers_turn_it_is_a_creature_and_no_planeswalker() {
    let (mut g, shifter) = shifting();
    let a = g.attacker;
    assert_eq!(types(&g, shifter), Types::CREATURE);
    assert_eq!(
        (g.s.power(&g.t, shifter), g.s.toughness(&g.t, shifter)),
        (3, 4)
    );
    assert_eq!(loyalty(&g, shifter), 4);
    // An effect that looks for a planeswalker does not find it: with no other planeswalker,
    // Bane has no target.
    let bane = to_hand(&mut g, a, "Bane");
    assert!(!offers(&mut g, bane));
    // CR 606.3 speaks of a permanent's loyalty abilities, not a planeswalker's.
    activate(&mut g, shifter, 1);
    assert_eq!((loyalty(&g, shifter), g.life(a)), (5, 21));
}

#[test]
fn combat_damage_to_it_as_a_creature_is_marked_and_removes_no_loyalty() {
    let (mut g, shifter) = shifting();
    let (a, d) = (g.attacker, g.defender());
    let bear = g.put(d, "Bear");
    g.pass_to_combat();
    g.pick(DecisionKind::Attacker, Opt::attack(shifter));
    g.pick(DecisionKind::Blocker, Opt::Block(bear));
    g.finish_combat();
    assert!(!g.on_battlefield(bear));
    assert!(g.on_battlefield(shifter));
    assert_eq!((g.s.object(shifter).damage(), loyalty(&g, shifter)), (2, 4));
    // Two more, from a spell, is lethal damage for a 3/4 creature: it is destroyed with its
    // loyalty counters still on it.
    bolt(&mut g, a, shifter);
    assert_eq!(g.s.object(shifter).zone(), Zone::Graveyard);
}

#[test]
fn on_the_opponents_turn_it_is_a_planeswalker_and_damage_removes_loyalty() {
    let (mut g, shifter) = shifting();
    let (a, d) = (g.attacker, g.defender());
    // A spell's damage on its controller's turn is marked on it and removes no loyalty.
    bolt(&mut g, a, shifter);
    assert_eq!((g.s.object(shifter).damage(), loyalty(&g, shifter)), (2, 4));
    assert!(g.on_battlefield(shifter));

    // The cleanup step removes the damage, and on the next turn, the opponent's, the layers
    // read whose turn it is again.
    let next = g.s.turn().number() + 1;
    to_main(&mut g, next);
    assert_eq!(g.s.turn().active(), d);
    assert_eq!(types(&g, shifter), Types::PLANESWALKER);
    let bane = to_hand(&mut g, d, "Bane");
    assert!(offers(&mut g, bane));
    bolt(&mut g, d, shifter);
    assert_eq!((g.s.object(shifter).damage(), loyalty(&g, shifter)), (0, 2));
}

#[test]
fn it_attacks_only_if_its_controller_has_controlled_it_since_the_turn_began() {
    let (mut g, shifter) = shifting();
    let bear = g.put(g.attacker, "Bear");
    g.s.board().set_sick(shifter, true);
    g.pass_to_combat();
    let attackers = g.expect(DecisionKind::Attacker);
    assert!(options(&attackers).contains(&Opt::attack(bear)));
    assert!(!options(&attackers).contains(&Opt::attack(shifter)));
}

#[test]
fn with_no_loyalty_counters_it_is_a_planeswalker_again_and_put_into_the_graveyard() {
    let (mut g, shifter) = shifting();
    // The −4 removes its last counters as a cost: the condition no longer holds, so it is a
    // planeswalker with 0 loyalty, which the state-based actions put into its owner's graveyard
    // (CR 704.5i).
    g.pick(
        DecisionKind::Priority,
        Opt::Activate {
            slot: shifter,
            ability: ObjectAbility::own(2),
        },
    );
    g.expect(DecisionKind::Priority);
    assert_eq!(g.s.object(shifter).zone(), Zone::Graveyard);
}

#[test]
fn a_planeswalker_that_is_also_a_creature_takes_damage_both_ways() {
    let (mut g, avatar) = game_with("Avatar");
    let a = g.attacker;
    assert_eq!(
        types(&g, avatar),
        Types::PLANESWALKER.union(Types::CREATURE)
    );
    // CR 120.3c and 120.3e: damage is marked on a creature, and removes that much loyalty from
    // a planeswalker, so a permanent that is both takes both.
    bolt(&mut g, a, avatar);
    assert_eq!((g.s.object(avatar).damage(), loyalty(&g, avatar)), (2, 2));
}

/// "During your turn" reads the permanent's controller after layer 2, the player who gained
/// control of it, not its owner (see CR 109.5): "For a static ability, this is the current
/// controller of the object it's on."
#[test]
fn under_another_players_control_it_is_a_creature_on_that_players_turn() {
    let (mut g, shifter) = shifting();
    let (a, d) = (g.attacker, g.defender());
    let next = g.s.turn().number() + 1;
    to_main(&mut g, next);
    assert_eq!(types(&g, shifter), Types::PLANESWALKER);
    steal(&mut g, d, shifter);
    assert_eq!(types(&g, shifter), Types::CREATURE);
    // On its owner's turn it is a planeswalker again.
    to_main(&mut g, next + 1);
    assert_eq!(g.s.turn().active(), a);
    assert_eq!(types(&g, shifter), Types::PLANESWALKER);
}

/// "Your" life total is that of the permanent's controller after layer 2.
#[test]
fn under_another_players_control_it_reads_that_players_life() {
    let (mut g, idol) = game_with("Idol");
    let (a, d) = (g.attacker, g.defender());
    g.s.board().set_life(a, 25);
    let next = g.s.turn().number() + 1;
    to_main(&mut g, next);
    assert_eq!(types(&g, idol), Types::ARTIFACT.union(Types::CREATURE));
    // Its new controller has 20 life, which is less than 21.
    steal(&mut g, d, idol);
    assert_eq!(types(&g, idol), Types::ARTIFACT);
}
