//! Exalted, battle cry and "attacks alone", the abilities that trigger on a declaration of
//! attackers, each shown with test cards in real combats: who triggers, how many times, and
//! which creatures get the bonus.

use vellum_card::effect::build::{create_attacking_tokens, defending_player};
use vellum_kernel::ids::{LargeCardIx, LargeSlot, SlotId as _};
use vellum_kernel::query::Copiable;

use super::LAND;
use super::begin;
use crate::facade::bitboard::Bitboard;
use crate::facade::card::{Ability, CardDef, Face, Players, Trigger, Types};
use crate::facade::ids::{Seat, Slot};
use crate::facade::profile::Breakpoint;
use crate::facade::replacement::event::{self, Event, Sink};
use crate::facade::state::{Zone, ZoneKey};
use crate::facade::zone::Place;
use crate::facade::{
    CardTable, Choice, Decision, DecisionKind, Decklist, GameTable, Large, Opt, Profile, Replay,
    Scratch, State, Step, TurnStep, apply, next,
};
use vellum_kernel::format::Format;
use vellum_kernel::two_player::TwoPlayerSeat as _;

/// A creature card of the test pool with its abilities.
macro_rules! creature {
    ($name:expr, $power:expr, $toughness:expr, $abilities:expr $(,)?) => {
        creature!($name, $power, $toughness, $abilities, &[])
    };
    ($name:expr, $power:expr, $toughness:expr, $abilities:expr, $tokens:expr $(,)?) => {
        CardDef {
            name: $name,
            shape: vellum_card::definition::Shape::Single,
            faces: &[Face {
                types: Types::CREATURE,
                power: Some($power),
                toughness: Some($toughness),
                abilities: $abilities,
                has_mana_cost: true,
                ..Face::EMPTY
            }],
            tokens: $tokens,
        }
    };
}

/// A 0/1 with exalted, as Noble Hierarch.
static HIERARCH: CardDef = creature!("Test Hierarch", 0, 1, &[Ability::exalted()]);
/// A 2/2 with battle cry, as Goblin Wardriver.
static CRIER: CardDef = creature!("Test Crier", 2, 2, &[Ability::battle_cry()]);
/// Hero of Bladehold's shape: battle cry, and "Whenever this creature attacks, create two 1/1
/// Soldier creature tokens that are tapped and attacking."
static HERO: CardDef = creature!(
    "Test Hero",
    3,
    4,
    &[
        Ability::battle_cry(),
        Ability::triggered(&Trigger::ATTACKS).effect(&create_attacking_tokens(
            Players::You,
            &SOLDIER,
            2,
            defending_player(),
        )),
    ],
    &[&SOLDIER],
);
static SOLDIER: CardDef = creature!("Test Soldier", 1, 1, &[]);
static BEAR: CardDef = creature!("Test Bear", 2, 2, &[]);

static CARDS: CardTable = CardTable::new(&[&LAND, &HIERARCH, &CRIER, &HERO, &SOLDIER, &BEAR]);

const DECK: &Decklist = &[
    (30, LAND.name),
    (4, HIERARCH.name),
    (4, CRIER.name),
    (4, HERO.name),
    (8, BEAR.name),
];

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
    /// declare attackers step. Returns how many abilities triggered on the declaration.
    fn attack(&mut self, attackers: &[Slot]) -> usize {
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
        self.s.triggers().len() + self.s.stack().len()
    }

    /// Puts the waiting triggers on the stack, `first` (a source and the number of its ability)
    /// first when it is among them, and resolves them all.
    fn resolve(&mut self, first: Option<(Slot, u8)>) {
        loop {
            let d = self.decide();
            if self.s.stack().is_empty() && self.s.triggers().is_empty() {
                return;
            }
            let wanted = first.and_then(|(source, number)| {
                (0..d.len() as u16).map(Choice).find(|&c| {
                    matches!(d.candidates.option(c), Some(Opt::Trigger(i))
                    if self.s.triggers().get(usize::from(i)).is_some_and(|tr| {
                        tr.of.source.map(|r| r.slot) == Some(source)
                            && tr.of.ability.number() == number
                    }))
                })
            });
            match d.kind {
                DecisionKind::TriggerOrder => {
                    let c = wanted.unwrap_or(Choice(0));
                    apply(&mut self.s, &self.t, &mut self.x, &mut Replay, c);
                }
                DecisionKind::Priority => self.choose(&d, Opt::Pass),
                kind => panic!("unexpected {kind:?}: {d:?}"),
            }
        }
    }

    fn pt(&self, slot: Slot) -> (i64, i64) {
        (
            i64::from(self.s.power(&self.t, slot)),
            i64::from(self.s.toughness(&self.t, slot)),
        )
    }

    /// The Soldier tokens on the battlefield.
    fn soldiers(&self) -> Vec<Slot> {
        self.s
            .battlefield()
            .iter()
            .copied()
            .filter(|&slot| self.s.definition_name(&self.t, slot) == SOLDIER.name)
            .collect()
    }
}

#[test]
fn each_exalted_permanent_triggers_for_a_creature_attacking_alone() {
    let mut g = Game::new();
    let me = g.me;
    g.put(me, HIERARCH.name);
    g.put(me, HIERARCH.name);
    let bear = g.put(me, BEAR.name);
    assert_eq!(g.attack(&[bear]), 2);
    g.resolve(None);
    assert_eq!(g.pt(bear), (4, 4));
}

#[test]
fn an_exalted_creature_attacking_alone_pumps_itself() {
    let mut g = Game::new();
    let me = g.me;
    let hierarch = g.put(me, HIERARCH.name);
    assert_eq!(g.attack(&[hierarch]), 1);
    g.resolve(None);
    assert_eq!(g.pt(hierarch), (1, 2));
}

#[test]
fn two_attackers_trigger_no_exalted() {
    let mut g = Game::new();
    let me = g.me;
    g.put(me, HIERARCH.name);
    let bears = [g.put(me, BEAR.name), g.put(me, BEAR.name)];
    assert_eq!(g.attack(&bears), 0);
    // One of them leaving combat after the declaration does not make the other attack alone.
    let left = g.s.permanent_at(bears[0]).unwrap();
    g.s.remove_from_combat(left);
    g.resolve(None);
    assert!(g.s.triggers().is_empty() && g.s.stack().is_empty());
    assert_eq!(g.pt(bears[1]), (2, 2));
}

#[test]
fn the_opponents_exalted_does_not_trigger_on_my_attack() {
    let mut g = Game::new();
    let (me, them) = (g.me, g.me.opponent());
    g.put(them, HIERARCH.name);
    let bear = g.put(me, BEAR.name);
    assert_eq!(g.attack(&[bear]), 0);
}

/// By [CR 508.4] the Soldiers are put onto the battlefield attacking, never declared, so the Hero
/// still attacks alone and exalted resolves even though three creatures then attack.
///
/// [CR 508.4]: https://yawgatog.com/resources/magic-rules/#R5084
#[test]
fn tokens_put_onto_the_battlefield_attacking_do_not_stop_exalted() {
    let mut g = Game::new();
    let me = g.me;
    g.put(me, HIERARCH.name);
    let hero = g.put(me, HERO.name);
    // Exalted, battle cry and the Soldiers.
    assert_eq!(g.attack(&[hero]), 3);
    g.resolve(Some((hero, 0)));
    assert_eq!(g.soldiers().len(), 2);
    assert_eq!(g.pt(hero), (4, 5), "exalted, and not its own battle cry");
    assert!(g.s.triggers().is_empty(), "the Soldiers trigger nothing");
}

#[test]
fn battle_cry_pumps_each_other_attacker_and_not_its_source() {
    let mut g = Game::new();
    let me = g.me;
    let crier = g.put(me, CRIER.name);
    let bears = [g.put(me, BEAR.name), g.put(me, BEAR.name)];
    let blocker = g.put(me.opponent(), BEAR.name);
    assert_eq!(g.attack(&[crier, bears[0], bears[1]]), 1);
    g.resolve(None);
    assert_eq!(g.pt(crier), (2, 2));
    assert_eq!(g.pt(bears[0]), (3, 2));
    assert_eq!(g.pt(bears[1]), (3, 2));
    assert_eq!(g.pt(blocker), (2, 2), "not attacking");
}

#[test]
fn two_battle_cries_pump_each_other() {
    let mut g = Game::new();
    let me = g.me;
    let criers = [g.put(me, CRIER.name), g.put(me, CRIER.name)];
    let bear = g.put(me, BEAR.name);
    assert_eq!(g.attack(&[criers[0], criers[1], bear]), 2);
    g.resolve(None);
    assert_eq!(g.pt(criers[0]), (3, 2));
    assert_eq!(g.pt(criers[1]), (3, 2));
    assert_eq!(g.pt(bear), (4, 2));
}

/// Battle cry pumps the creatures attacking as it resolves: Soldiers created by a trigger that
/// resolved first get +1/+0, and Soldiers created after it get nothing.
#[test]
fn battle_cry_pumps_tokens_created_attacking_before_it_resolves() {
    // Put on the stack first, battle cry resolves last.
    let mut g = Game::new();
    let me = g.me;
    let hero = g.put(me, HERO.name);
    assert_eq!(g.attack(&[hero]), 2);
    g.resolve(Some((hero, 0)));
    let soldiers = g.soldiers();
    assert_eq!(soldiers.len(), 2);
    for soldier in soldiers {
        assert_eq!(g.pt(soldier), (2, 1));
    }
    assert_eq!(g.pt(hero), (3, 4));

    // Put on the stack last, battle cry resolves before the Soldiers exist.
    let mut g = Game::new();
    let me = g.me;
    let hero = g.put(me, HERO.name);
    assert_eq!(g.attack(&[hero]), 2);
    g.resolve(Some((hero, 1)));
    let soldiers = g.soldiers();
    assert_eq!(soldiers.len(), 2);
    for soldier in soldiers {
        assert_eq!(g.pt(soldier), (1, 1));
    }
}

/// [CR 702.83b] says "A creature 'attacks alone' if it's the only creature declared as an attacker
/// in a given combat phase." Each declaration of attackers is matched on its own, so a second
/// combat phase in which one creature attacks triggers exalted again.
///
/// [CR 702.83b]: https://yawgatog.com/resources/magic-rules/#R70283b
#[test]
fn exalted_triggers_again_in_an_additional_combat() {
    let mut g = Game::new();
    let me = g.me;
    g.put(me, HIERARCH.name);
    let bear = g.put(me, BEAR.name);
    let declaration = Event::Attack {
        player: me,
        attackers: Bitboard::single(bear),
    };
    for combat in 1..=2 {
        event::settle(&mut g.s, &g.t, &mut g.x.events, declaration).unwrap();
        assert_eq!(g.s.triggers().len(), 1);
        g.resolve(None);
        assert_eq!(g.pt(bear), (2 + combat, 2 + combat));
    }
}

/// A stack of two tokens in one slot (`State<Large>`) is two creatures, so a declaration of
/// the stack alone has no creature attacking alone.
#[test]
fn a_stack_of_two_tokens_does_not_attack_alone() {
    let t = GameTable::new(Format::CONSTRUCTED, &CARDS, [DECK, DECK]).unwrap();
    let mut s = State::<Large>::deal(&t, 3, Profile::EXACT).unwrap();
    let mut x = Scratch::<Large>::new();
    let me = s.turn().active();
    let cards = s.zone(ZoneKey::Of(me, Zone::Library)) | s.zone(ZoneKey::Of(me, Zone::Hand));
    let hierarch = crate::fixture_slots(cards)
        .find(|&slot: &LargeSlot| {
            s.card_def(&t, slot)
                .is_some_and(|c| c.name == HIERARCH.name)
        })
        .unwrap();
    s.move_object(&mut Sink::off(), hierarch, Zone::Battlefield, Place::Top)
        .unwrap();
    let token_stack = |s: &mut State<Large>, count: u64| {
        let slot = LargeSlot::pool()
            .find(|&slot| s.object(slot).zone() == Zone::Nowhere)
            .unwrap();
        let card: LargeCardIx = t.index_named(SOLDIER.name).unwrap();
        s.make_token_stack(&t, slot, me, Copiable::of_card(card), count)
            .unwrap();
        s.move_object(&mut Sink::off(), slot, Zone::Battlefield, Place::Top)
            .unwrap();
        slot
    };
    let pair = token_stack(&mut s, 2);
    let declaration = |slot| Event::Attack {
        player: me,
        attackers: Bitboard::single(slot),
    };
    event::settle(&mut s, &t, &mut x.events, declaration(pair)).unwrap();
    assert!(s.triggers().is_empty(), "two Soldiers attack");
    let single = token_stack(&mut s, 1);
    event::settle(&mut s, &t, &mut x.events, declaration(single)).unwrap();
    assert_eq!(s.triggers().len(), 1, "one Soldier attacks alone");
}
