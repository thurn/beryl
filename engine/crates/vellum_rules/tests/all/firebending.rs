//! Firebending ([CR 702.189a]): "“Firebending N” means “Whenever this creature attacks, add N
//! {R}. Until end of combat, you don’t lose this mana as steps and phases end.”" Shown with test
//! cards in real combats: the mana stays from the declare attackers step to the end of combat
//! step and is gone in the second main phase, other mana still empties between the steps of
//! combat, each instance adds its own mana, and the ability uses the stack.
//!
//! [CR 702.189a]: https://yawgatog.com/resources/magic-rules/#R702189a

use vellum_card::CounterKind;
use vellum_card::effect::build::{add_counters, this};
use vellum_card::mana::mana;
use vellum_card::prelude::firebending;
use vellum_kernel::fixed::Full;

use super::LAND;
use super::begin;
use crate::Other as _;
use crate::facade::card::{Ability, CardDef, Cost, Face, ManaColor, ObjectAbility, Types};
use crate::facade::ids::{Seat, Slot};
use crate::facade::profile::Breakpoint;
use crate::facade::replacement::event::Sink;
use crate::facade::state::{Zone, ZoneKey};
use crate::facade::zone::Place;
use crate::facade::{
    CardTable, Choice, Decision, DecisionKind, Decklist, GameTable, Large, Opt, Profile, Replay,
    Scratch, State, Step, TurnStep, apply, next,
};
use vellum_kernel::format::Format;

/// "Firebending 3. {R}{R}{R}: Put a +1/+1 counter on this creature.", a 4/3 as Zuko, Exiled
/// Prince: its own ability spends exactly what its firebending adds.
static FIREBENDER: CardDef = CardDef {
    name: "Test Firebender",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        power: Some(4),
        toughness: Some(3),
        abilities: &[
            firebending(3),
            Ability::activated(Cost::mana(mana("{R}{R}{R}"))).effect(&add_counters(
                this(),
                CounterKind::PlusOne,
                1,
            )),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// A 1/1 with two instances of firebending 1.
static TWIN: CardDef = CardDef {
    name: "Test Twice Firebending",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        power: Some(1),
        toughness: Some(1),
        abilities: &[firebending(1), firebending(1)],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static CARDS: CardTable = CardTable::new(&[&LAND, &FIREBENDER, &TWIN]);

const DECK: &Decklist = &[(40, LAND.name), (4, FIREBENDER.name), (4, TWIN.name)];

/// The red mana in `player`'s pool.
fn red(s: &State, player: Seat) -> u8 {
    s.player(player).mana().amounts_u8()[ManaColor::Red.index()]
}

/// A game stopped at the active player's first precombat main phase.
struct Game {
    t: GameTable,
    s: State,
    x: Scratch,
    me: Seat,
    /// A decision reached and not yet answered.
    pending: Option<Decision>,
}

impl Game {
    fn new() -> Self {
        let t = GameTable::new(Format::CONSTRUCTED, &CARDS, [DECK, DECK]).unwrap();
        let profile = Profile {
            breakpoint: Some(Breakpoint {
                turn: 1,
                step: TurnStep::PrecombatMain,
            }),
            ..Profile::EXACT
        };
        let mut s = State::new(&t, 3, profile).unwrap();
        let d = begin(&t, &mut s);
        assert_eq!(d.kind, DecisionKind::Priority);
        let me = s.turn().active();
        Game {
            t,
            s,
            x: Scratch::new(),
            me,
            pending: None,
        }
    }

    /// Puts a card named `name` of `player`'s onto the battlefield, as if it had been there
    /// since the turn began.
    fn put(&mut self, player: Seat, name: &str) -> Slot {
        let cards = self.s.zone(ZoneKey::Of(player, Zone::Library))
            | self.s.zone(ZoneKey::Of(player, Zone::Hand));
        let slot = crate::fixture_slots(cards)
            .find(|&slot| {
                self.s.definition_name(&self.t, slot) == name
                    && self.s.object(slot).zone() != Zone::Battlefield
            })
            .unwrap();
        self.s
            .move_object(&mut Sink::off(), slot, Zone::Battlefield, Place::Top)
            .unwrap();
        self.s.board().set_sick(slot, false);
        slot
    }

    fn decide(&mut self) -> Decision {
        if let Some(d) = self.pending.take() {
            return d;
        }
        match next(&mut self.s, &self.t, &mut self.x, &mut Replay) {
            Step::Decide(d) => d,
            Step::Over(o) => panic!("the game ended: {o:?}"),
        }
    }

    fn choose(&mut self, d: &Decision, opt: Opt) {
        let i = (0..d.len() as u16)
            .find(|&i| d.candidates.option(Choice(i)) == Some(opt))
            .unwrap_or_else(|| panic!("{opt:?} not offered: {d:?}"));
        apply(&mut self.s, &self.t, &mut self.x, &mut Replay, Choice(i));
    }

    /// Moves to combat and declares `attackers`, attacking the opponent, and stops in the
    /// declare attackers step with the triggers waiting.
    fn attack(&mut self, attackers: &[Slot]) {
        let turn = self.s.turn().number();
        self.s.set_profile(Profile {
            breakpoint: Some(Breakpoint {
                turn,
                step: TurnStep::DeclareAttackers,
            }),
            ..Profile::EXACT
        });
        let d = self.decide();
        self.choose(&d, Opt::Pass);
        for &slot in attackers {
            let d = self.decide();
            assert_eq!(d.kind, DecisionKind::Attacker, "{d:?}");
            self.choose(&d, Opt::attack(slot));
        }
        let mut d = self.decide();
        if d.kind == DecisionKind::Attacker {
            self.choose(&d, Opt::Done);
            d = self.decide();
        }
        assert_eq!(self.s.turn().step(), TurnStep::DeclareAttackers, "{d:?}");
        self.pending = Some(d);
    }

    /// Puts the waiting triggers on the stack and resolves them all.
    fn resolve(&mut self) {
        loop {
            let d = self.decide();
            if self.s.stack().is_empty() && self.s.triggers().is_empty() {
                self.pending = Some(d);
                return;
            }
            match d.kind {
                DecisionKind::TriggerOrder => {
                    apply(&mut self.s, &self.t, &mut self.x, &mut Replay, Choice(0));
                }
                DecisionKind::Priority => self.choose(&d, Opt::Pass),
                kind => panic!("unexpected {kind:?}: {d:?}"),
            }
        }
    }

    /// Passes and declares no blockers until the active player's priority in `step`, which a
    /// breakpoint asks for even when they could only pass.
    fn advance_to(&mut self, step: TurnStep) {
        let turn = self.s.turn().number();
        self.s.set_profile(Profile {
            breakpoint: Some(Breakpoint { turn, step }),
            ..Profile::EXACT
        });
        loop {
            let d = self.decide();
            if self.s.turn().step() == step && d.kind == DecisionKind::Priority {
                self.pending = Some(d);
                return;
            }
            match d.kind {
                DecisionKind::Priority => self.choose(&d, Opt::Pass),
                DecisionKind::Blocker | DecisionKind::Attacker => self.choose(&d, Opt::Done),
                kind => panic!("unexpected {kind:?}: {d:?}"),
            }
        }
    }
}

#[test]
fn firebending_mana_lasts_through_combat_and_is_lost_in_the_second_main_phase() {
    let mut g = Game::new();
    let me = g.me;
    let zuko = g.put(me, FIREBENDER.name);
    g.attack(&[zuko]);
    g.resolve();
    assert_eq!(red(&g.s, me), 3);
    for step in [
        TurnStep::DeclareBlockers,
        TurnStep::CombatDamage,
        TurnStep::EndOfCombat,
    ] {
        g.advance_to(step);
        assert_eq!(red(&g.s, me), 3, "kept into {step:?}");
    }
    g.advance_to(TurnStep::PostcombatMain);
    assert_eq!(red(&g.s, me), 0);
    assert!(g.s.player(me).kept_mana().is_empty());
}

#[test]
fn other_mana_added_during_combat_is_lost_between_its_steps() {
    let mut g = Game::new();
    let me = g.me;
    let zuko = g.put(me, FIREBENDER.name);
    g.attack(&[zuko]);
    g.resolve();
    g.s.add_mana(me, None, ManaColor::Red, 2).unwrap();
    g.s.add_mana(me, None, ManaColor::Green, 1).unwrap();
    g.advance_to(TurnStep::DeclareBlockers);
    assert_eq!(red(&g.s, me), 3, "only the firebending mana");
    assert_eq!(
        g.s.player(me).mana().amounts_u8()[ManaColor::Green.index()],
        0
    );
}

/// Mana of one kind is the same however it was made: a player who spent part of the red mana
/// keeps what is left of the firebending mana, up to what it added.
#[test]
fn spending_part_of_the_red_mana_keeps_the_rest() {
    let mut g = Game::new();
    let me = g.me;
    let zuko = g.put(me, FIREBENDER.name);
    g.attack(&[zuko]);
    g.resolve();
    g.s.spend_mana(me, ManaColor::Red, 2);
    g.advance_to(TurnStep::DeclareBlockers);
    assert_eq!(red(&g.s, me), 1);
    assert_eq!(g.s.player(me).kept_mana().len(), 1);
    g.advance_to(TurnStep::CombatDamage);
    assert_eq!(red(&g.s, me), 1);
}

#[test]
fn each_instance_of_firebending_adds_its_own_mana() {
    let mut g = Game::new();
    let me = g.me;
    let twin = g.put(me, TWIN.name);
    g.attack(&[twin]);
    assert_eq!(g.s.triggers().len() + g.s.stack().len(), 2);
    g.resolve();
    assert_eq!(red(&g.s, me), 2);
    g.advance_to(TurnStep::CombatDamage);
    assert_eq!(red(&g.s, me), 2);
}

/// Firebending is no mana ability: it goes on the stack, where it can be responded to, and adds
/// nothing until it resolves.
#[test]
fn firebending_uses_the_stack() {
    let mut g = Game::new();
    let me = g.me;
    let zuko = g.put(me, FIREBENDER.name);
    g.attack(&[zuko]);
    let d = g.decide();
    assert_eq!(
        d.kind,
        DecisionKind::Priority,
        "the trigger is on the stack: {d:?}"
    );
    assert_eq!(g.s.stack().len(), 1);
    assert_eq!(red(&g.s, me), 0);
    g.pending = Some(d);
    g.resolve();
    assert_eq!(red(&g.s, me), 3);
}

/// The kept mana pays for an ability in a later step of combat: the declare blockers step.
#[test]
fn firebending_mana_pays_in_the_declare_blockers_step() {
    let mut g = Game::new();
    let me = g.me;
    let zuko = g.put(me, FIREBENDER.name);
    g.put(me.other(), FIREBENDER.name);
    g.attack(&[zuko]);
    g.resolve();
    g.advance_to(TurnStep::DeclareBlockers);
    let d = g.decide();
    assert_eq!(d.kind, DecisionKind::Priority, "{d:?}");
    g.choose(
        &d,
        Opt::Activate {
            slot: zuko,
            ability: ObjectAbility::own(1),
        },
    );
    g.resolve();
    assert_eq!(red(&g.s, me), 0);
    assert_eq!(g.s.power(&g.t, zuko), 5);
}

/// One marker per mana kept: a fifth beside the pool's four in `Small` is `Full`, which moves
/// the game to `Large`, where every one is kept.
#[test]
fn a_fifth_kept_mana_needs_the_large_layout() {
    let t = GameTable::new(Format::CONSTRUCTED, &CARDS, [DECK, DECK]).unwrap();
    let mut s = State::new(&t, 3, Profile::EXACT).unwrap();
    let me = s.turn().active();
    s.add_kept_mana(me, None, ManaColor::Red, 4).unwrap();
    assert!(matches!(
        s.add_kept_mana(me, None, ManaColor::Red, 1),
        Err(Full { .. })
    ));

    let mut s = State::<Large>::deal(&t, 3, Profile::EXACT).unwrap();
    let me = s.turn().active();
    s.add_kept_mana(me, None, ManaColor::Red, 3).unwrap();
    s.add_kept_mana(me, None, ManaColor::Red, 2).unwrap();
    s.empty_mana_pools(true);
    assert_eq!(s.player(me).mana().amounts_u8()[ManaColor::Red.index()], 5);
    assert_eq!(s.player(me).kept_mana().len(), 5);
    assert!(s.player(me).remembered_mana().is_empty());
    s.empty_mana_pools(false);
    assert_eq!(s.player(me).mana().amounts_u8()[ManaColor::Red.index()], 0);
    assert!(s.player(me).kept_mana().is_empty());
}

/// Absent cost: a game whose cards make no mana that remembers never reads the markers, and
/// one with firebending does.
#[test]
fn only_a_game_with_firebending_has_the_capability() {
    use crate::facade::table::Capability;
    static PLAIN: CardTable = CardTable::new(&[&LAND]);
    const LANDS: &Decklist = &[(40, LAND.name)];
    let t = GameTable::new(Format::CONSTRUCTED, &CARDS, [DECK, DECK]).unwrap();
    assert!(t.can(Capability::RemembersMana));
    let plain = GameTable::new(Format::CONSTRUCTED, &PLAIN, [LANDS, LANDS]).unwrap();
    assert!(!plain.can(Capability::RemembersMana));
}
