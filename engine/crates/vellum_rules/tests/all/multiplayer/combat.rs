//! Combat with the attack multiple players option (CR 802): each attacker attacks a defending
//! player of its own, each defending player declares blockers in turn order from the active
//! player and blocks only the creatures attacking them, "defending player" in an attacker's
//! ability is the player it attacks, and goad keeps the players a goaded creature may attack
//! apart. P0 is the active player in every game.

use vellum_card::{Amount, Effect, Players, SpecIx, Trigger};

use crate::LAND;
use crate::facade::card::{Ability, CardDef, Cost, Face, Objects, TargetSpec, Types};
use crate::facade::game::Game;
use crate::facade::ids::Seat;
use crate::facade::resolution::Resolution;
use crate::facade::state::{
    AbilityRef, AttackTarget, StackEntry, StackItem, Target, TurnStep, Zone, ZoneKey,
};
use crate::facade::{
    CardTable, Choice, Decision, DecisionKind, Decklist, GameTable, Large, Opt, Profile, Replay,
    Scratch, State, Step, apply, next,
};
use vellum_card::FaceAbility;
use vellum_card::FaceIx;
use vellum_kernel::Number as _;
use vellum_kernel::format::Format;

type Slot = <Large as crate::facade::Layout>::Slot;

static BEAR: CardDef = CardDef {
    name: "Test Bear",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        power: Some(2),
        toughness: Some(2),
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// "Whenever this creature attacks, defending player loses 1 life."
static RAIDER: CardDef = CardDef {
    name: "Test Raider",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        // No combat damage, so the life lost is the trigger's alone.
        power: Some(0),
        toughness: Some(1),
        abilities: &[
            Ability::triggered(&Trigger::ATTACKS).effect(&Effect::LoseLife {
                player: Players::DefendingPlayer,
                amount: Amount::Fixed(1),
            }),
        ],
        ..Face::EMPTY
    }],
    tokens: &[],
};

static ANY_CREATURE: [TargetSpec; 1] = [TargetSpec::creature()];
static GOAD_TARGET: Effect = Effect::Goad(Objects::Target(SpecIx::new(0)));
/// "{0}: Goad target creature."
static GOAD: Ability = Ability::activated(Cost::NONE)
    .targeting(&ANY_CREATURE)
    .effect(&GOAD_TARGET);

static GOADER: CardDef = CardDef {
    name: "Test Goader",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::ARTIFACT,
        abilities: &[GOAD],
        ..Face::EMPTY
    }],
    tokens: &[],
};

static CARDS: CardTable = CardTable::new(&[&LAND, &BEAR, &RAIDER, &GOADER]);

const DECK: &Decklist = &[
    (20, "Test Land"),
    (4, "Test Bear"),
    (2, "Test Raider"),
    (1, "Test Goader"),
];

struct Pod {
    t: GameTable,
    s: State<Large>,
    x: Scratch<Large>,
}

/// A game of `seats` seats at P0's first precombat main phase, P0 holding priority.
fn pod(seats: usize) -> Pod {
    pod_from(seats, Seat::P0)
}

/// A game of `seats` seats at `active`'s first precombat main phase, `active` holding
/// priority.
fn pod_from(seats: usize, active: Seat) -> Pod {
    let decks = vec![DECK; seats];
    let sideboards: Vec<&Decklist> = vec![&[]; seats];
    let t = GameTable::for_seats(Format::CONSTRUCTED, &CARDS, &decks, &sideboards).unwrap();
    let mut s = State::<Large>::deal(&t, 5, Profile::EXACT).unwrap();
    s.board().begin_at(1, active, TurnStep::PrecombatMain);
    Pod {
        t,
        s,
        x: Scratch::new(),
    }
}

impl Pod {
    /// Puts a card named `name` of `owner`'s onto the battlefield from their library or hand.
    fn put(&mut self, owner: Seat, name: &str) -> Slot {
        let cards = self.s.zone(ZoneKey::Of(owner, Zone::Library))
            | self.s.zone(ZoneKey::Of(owner, Zone::Hand));
        let slot = (crate::fixture_slots(cards))
            .find(|&slot| self.s.definition_name(&self.t, slot) == name)
            .expect("a card of that name");
        self.s.board().place(slot, Zone::Battlefield).unwrap();
        crate::facade::rederive(&mut self.s, &self.t).unwrap();
        slot
    }

    fn decide(&mut self) -> Decision<Large> {
        match next(&mut self.s, &self.t, &mut self.x, &mut Replay) {
            Step::Decide(d) => d,
            Step::Over(o) => panic!("the game ended: {o:?}"),
        }
    }

    /// Passes priority until a decision of `kind`.
    fn pass_until(&mut self, kind: DecisionKind) -> Decision<Large> {
        loop {
            let d = self.decide();
            if d.kind == kind {
                return d;
            }
            assert_eq!(d.kind, DecisionKind::Priority, "{d:?}");
            self.pick(&d, Opt::Pass);
        }
    }

    /// Answers `d` with the option `opt`.
    fn pick(&mut self, d: &Decision<Large>, opt: Opt<Large>) {
        let i = (0..d.len() as u16)
            .find(|&i| d.candidates.option(Choice(i)) == Some(opt))
            .unwrap_or_else(|| panic!("{opt:?} not offered in {d:?}"));
        apply(&mut self.s, &self.t, &mut self.x, &mut Replay, Choice(i));
    }

    /// Declares each of `attacks`, a creature and the player it attacks, then finishes the
    /// declaration if it is still open: with no creature left to declare, the engine finishes
    /// it without asking.
    fn attack(&mut self, attacks: &[(Slot, Seat)]) {
        let mut d = self.pass_until(DecisionKind::Attacker);
        for &(creature, player) in attacks {
            assert_eq!(d.kind, DecisionKind::Attacker);
            self.pick(&d, Opt::attack(creature));
            let aim = self.decide();
            assert_eq!(aim.kind, DecisionKind::AttackTarget);
            self.pick(&aim, Opt::AttackPlayer(player));
            assert_eq!(self.s.defending_player(creature), Some(player));
            d = self.decide();
        }
        if d.kind == DecisionKind::Attacker {
            self.pick(&d, Opt::Done);
        }
    }

    /// Resolves the activated ability `ability` of `source`, controlled by its owner, with
    /// `target` its one object target.
    fn resolve(&mut self, source: Slot, ability: &'static Ability, target: Slot) {
        let source = self.s.object_ref(source);
        let mut entry = StackEntry::<Large>::new(StackItem::Activated {
            of: AbilityRef {
                source: Some(source),
                card: self.s.copiable(source.slot).record(&self.t).0,
                face: FaceIx::default(),
                ability: FaceAbility::own(0),
                controller: self.s.object(source.slot).owner().unwrap().into(),
            },
            modes: vellum_card::ModePicks::default(),
            paid: None,
        });
        entry
            .targets
            .push(Target::object(SpecIx::new(0), self.s.object_ref(target)));
        let legal = crate::facade::stack::resolve::legal_targets(&self.s, &self.t, &entry, ability);
        let mut resolution = Resolution::new(entry, ability, legal, None);
        let mut game = Game::new(&mut self.s, &self.t, &mut self.x.events);
        let flow = crate::facade::interpret::resolve(&mut game, &mut resolution);
        assert!(resolution.question.is_none());
        assert_eq!(crate::facade::interpret::finish(&mut game, flow), Ok(false));
        crate::facade::rederive(&mut self.s, &self.t).unwrap();
    }
}

/// CR 802.3: each attacker attacks a defending player of its own, chosen from every defending
/// player. In a game of four and in a game of six.
#[test]
fn two_attackers_attack_two_different_players() {
    for seats in [4, 6] {
        let mut g = pod(seats);
        let first = g.put(Seat::P0, "Test Bear");
        let second = g.put(Seat::P0, "Test Bear");
        let last = Seat::ALL[seats - 1];
        let mut d = g.pass_until(DecisionKind::Attacker);
        g.pick(&d, Opt::attack(first));
        let aim = g.decide();
        let offered: Vec<_> = aim.candidates.options().collect();
        let players: Vec<_> = (1..seats)
            .map(|i| Opt::AttackPlayer(Seat::ALL[i]))
            .collect();
        assert_eq!(offered, players, "every defending player, in turn order");
        g.pick(&aim, Opt::AttackPlayer(Seat::P1));
        d = g.decide();
        // Declaring every interchangeable attacker in one pick needs a single target.
        assert!(
            !d.candidates
                .options()
                .any(|o| matches!(o, Opt::AttackAll(_)))
        );
        g.pick(&d, Opt::attack(second));
        let aim = g.decide();
        g.pick(&aim, Opt::AttackPlayer(last));
        assert_eq!(
            g.s.object(first).attack_target(),
            Some(AttackTarget::Player(Seat::P1))
        );
        assert_eq!(
            g.s.object(second).attack_target(),
            Some(AttackTarget::Player(last))
        );
        assert_eq!(g.s.defending_player(second), Some(last), "{seats} seats");
    }
}

/// CR 802.4: the defending players being attacked declare blockers one after another in turn
/// order from the active player, and each blocks only with their own creatures and only the
/// creatures attacking them (CR 802.4a). P2, who is not attacked, is not asked.
#[test]
fn each_defending_player_blocks_only_their_attackers_in_turn_order() {
    let mut g = pod(4);
    let at_p3 = g.put(Seat::P0, "Test Bear");
    let at_p1 = g.put(Seat::P0, "Test Bear");
    let p1_bear = g.put(Seat::P1, "Test Bear");
    let p2_bear = g.put(Seat::P2, "Test Bear");
    let p3_bear = g.put(Seat::P3, "Test Bear");
    // A second creature keeps P3's declaration open after the first block, so the test can
    // look at the blocks before combat damage.
    let p3_second = g.put(Seat::P3, "Test Bear");
    g.attack(&[(at_p3, Seat::P3), (at_p1, Seat::P1)]);

    let d = g.pass_until(DecisionKind::Blocker);
    assert_eq!(d.player, Seat::P1);
    let blockers: Vec<_> = d.candidates.options().collect();
    assert_eq!(blockers, [Opt::Done, Opt::Block(p1_bear)]);
    // Only the creature attacking P1 can be blocked, so the engine applies that block without
    // asking, and with no creature left to block with, finishes P1's declaration.
    g.pick(&d, Opt::Block(p1_bear));
    let d = g.decide();
    assert!(g.s.object(p1_bear).blocks(at_p1));
    assert_eq!(d.kind, DecisionKind::Blocker);
    assert_eq!(d.player, Seat::P3, "P2 is not attacked");
    let blockers: Vec<_> = d.candidates.options().collect();
    assert_eq!(blockers, [Opt::Done, Opt::Block(p3_bear)]);
    g.pick(&d, Opt::Block(p3_bear));
    let d = g.decide();
    assert_eq!((d.kind, d.player), (DecisionKind::Blocker, Seat::P3));
    let blockers: Vec<_> = d.candidates.options().collect();
    assert_eq!(blockers, [Opt::Done, Opt::Block(p3_second)]);
    assert!(g.s.object(p1_bear).blocks(at_p1));
    assert!(g.s.object(p3_bear).blocks(at_p3));
    assert!(!g.s.object(p2_bear).is_blocking());
}

/// CR 802.2a: "defending player" in an ability of an attacking creature is the player that
/// creature attacks. P1 is active, and its Raider attacks P0, the last defending player in turn
/// order, not the first, P2.
#[test]
fn defending_player_in_an_attack_trigger_is_the_player_attacked() {
    let mut g = pod_from(4, Seat::P1);
    let raider = g.put(Seat::P1, "Test Raider");
    let life = |g: &Pod| -> Vec<i64> {
        (Seat::ALL[..4].iter())
            .map(|&p| g.s.player(p).life().to_i64())
            .collect()
    };
    let before = life(&g);
    g.attack(&[(raider, Seat::P0)]);
    // Everyone passes until the trigger has resolved.
    while life(&g) == before {
        assert_eq!(g.s.turn().number(), 1, "the trigger resolved this turn");
        let d = g.decide();
        assert_eq!(d.kind, DecisionKind::Priority, "{d:?}");
        g.pick(&d, Opt::Pass);
    }
    for (i, &p) in Seat::ALL[..4].iter().enumerate() {
        let lost = i64::from(p == Seat::P0);
        assert_eq!(
            g.s.player(p).life().to_i64(),
            before[i] - lost,
            "{p:?} loses {lost}"
        );
    }
}

/// CR 701.15b with CR 802.3a: a goaded creature attacks a player other than each goader if
/// able, so of three defending players it may attack the two who didn't goad it, and only the
/// one left once a second player goads it too. P2 is active, so the defending players in turn
/// order are P3, P0 and P1.
#[test]
fn a_goaded_creature_attacks_a_player_other_than_its_goaders() {
    for (goaders, expected) in [
        (&[Seat::P1][..], &[Seat::P3, Seat::P0][..]),
        (&[Seat::P0, Seat::P1][..], &[Seat::P3][..]),
    ] {
        let mut g = pod_from(4, Seat::P2);
        let bear = g.put(Seat::P2, "Test Bear");
        // A second creature that can attack keeps the declaration open after the bear's
        // target is chosen.
        g.put(Seat::P2, "Test Raider");
        for &goader in goaders {
            let source = g.put(goader, "Test Goader");
            g.resolve(source, &GOAD, bear);
        }
        // It attacks if able, and is the only creature that can, so the engine may declare it
        // without asking.
        let mut d = g.decide();
        while d.kind == DecisionKind::Priority {
            g.pick(&d, Opt::Pass);
            d = g.decide();
        }
        if d.kind == DecisionKind::Attacker {
            g.pick(&d, Opt::attack(bear));
        }
        let offered: Vec<_> = match g.decide() {
            aim if aim.kind == DecisionKind::AttackTarget => aim.candidates.options().collect(),
            // One player left is applied without asking.
            d => {
                assert_eq!(d.kind, DecisionKind::Attacker, "{d:?}");
                vec![Opt::AttackPlayer(
                    g.s.defending_player(bear).expect("attacking a player"),
                )]
            }
        };
        let expected: Vec<_> = expected.iter().map(|&p| Opt::AttackPlayer(p)).collect();
        assert_eq!(offered, expected, "goaded by {goaders:?}");
    }
}
