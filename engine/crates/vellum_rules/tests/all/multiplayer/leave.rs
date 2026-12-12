//! Leaving a game that goes on (CR 800.4): the examples of CR 800.4a, a turn whose active
//! player leaves (CR 800.4j), and how the game ends once players have left (CR 104.2a,
//! CR 104.4a). Each game seats four players, P0 to P3, unless the test says otherwise.

use vellum_card::effect::build::{modify, target};
use vellum_card::{Duration, LayerSpec, Objects};

use crate::LAND;
use crate::facade::card::{
    Ability, CardDef, Face, FaceAbility, FaceIx, Modification, SpecIx, Subtype, SubtypeWords,
    Subtypes, TargetSpec, Types,
};
use crate::facade::game::Game;
use crate::facade::ids::{LargeCardIx, Seat};
use crate::facade::replacement::event::Event;
use crate::facade::resolution::Resolution;
use crate::facade::state::{
    AbilityRef, ObjectRef, StackEntry, StackItem, Target, TurnStep, Zone, ZoneKey,
};
use crate::facade::{
    CardTable, Decision, DecisionKind, Decklist, GameTable, Large, Outcome, Profile, Replay,
    Scratch, State, Step, concede, next,
};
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

static MYR: CardDef = CardDef {
    name: "Test Myr",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::ARTIFACT.union(Types::CREATURE),
        power: Some(1),
        toughness: Some(1),
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// Mind Control's shape: "Enchant creature. You control enchanted creature."
static MIND_CONTROL: CardDef = CardDef {
    name: "Test Mind Control",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::ENCHANTMENT,
        subtypes: SubtypeWords::new(Subtypes::of(&[Subtype::Aura])),
        abilities: &[
            Ability::spell().target(&TargetSpec::creature()),
            Ability::static_ability(&LayerSpec {
                affected: Objects::AttachedTo,
                condition: None,
                modifications: &[Modification::Control],
            }),
        ],
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// An artifact standing in for Genesis Chamber, whose tokens the test places itself.
static CHAMBER: CardDef = CardDef {
    name: "Test Chamber",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::ARTIFACT,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static CARDS: CardTable = CardTable::new(&[&LAND, &BEAR, &MYR, &MIND_CONTROL, &CHAMBER]);

const DECK: &Decklist = &[
    (20, "Test Land"),
    (8, "Test Bear"),
    (1, "Test Myr"),
    (1, "Test Mind Control"),
    (1, "Test Chamber"),
];

/// Act of Treason's control change: "Gain control of target creature until end of turn."
static TREASON: Ability = Ability::activated(vellum_card::Cost::NONE)
    .targeting(&[TargetSpec::creature()])
    .effect(&modify(
        target(),
        &[Modification::Control],
        Duration::EndOfTurn,
    ));

struct Pod {
    t: GameTable,
    s: State<Large>,
    x: Scratch<Large>,
}

/// A game of `seats` seats at P0's first precombat main phase, P0 holding priority.
fn pod(seats: usize) -> Pod {
    let decks = vec![DECK; seats];
    let sideboards: Vec<&Decklist> = vec![&[]; seats];
    let t = GameTable::for_seats(Format::CONSTRUCTED, &CARDS, &decks, &sideboards).unwrap();
    let mut s = State::<Large>::deal(&t, 3, Profile::EXACT).unwrap();
    s.board().begin_at(1, Seat::P0, TurnStep::PrecombatMain);
    Pod {
        t,
        s,
        x: Scratch::recording(),
    }
}

impl Pod {
    /// Puts a card named `name` of `owner`'s onto the battlefield, from their library or hand.
    fn put(&mut self, owner: Seat, name: &str) -> Slot {
        let cards = self.s.zone(ZoneKey::Of(owner, Zone::Library))
            | self.s.zone(ZoneKey::Of(owner, Zone::Hand));
        let slot = (crate::fixture_slots(cards))
            .find(|&slot| self.s.definition_name(&self.t, slot) == name)
            .expect("a card of that name");
        self.s.board().place(slot, Zone::Battlefield).unwrap();
        self.refresh();
        slot
    }

    fn refresh(&mut self) {
        crate::facade::rederive(&mut self.s, &self.t).unwrap();
    }

    /// The next decision, with state-based actions performed.
    fn decide(&mut self) -> Decision<Large> {
        match next(&mut self.s, &self.t, &mut self.x, &mut Replay) {
            Step::Decide(d) => d,
            Step::Over(o) => panic!("the game ended: {o:?}"),
        }
    }

    fn concede(&mut self, player: Seat) {
        concede(&mut self.s, &self.t, &mut self.x, player);
    }

    fn zone(&self, slot: Slot) -> Zone {
        self.s.object(slot).zone()
    }

    /// Resolves `ability` of the permanent `source`, controlled by its owner, with `target`
    /// its one object target.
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
        let target: ObjectRef<Large> = self.s.object_ref(target);
        entry.targets.push(Target::object(SpecIx::new(0), target));
        let legal = crate::facade::stack::resolve::legal_targets(&self.s, &self.t, &entry, ability);
        let mut resolution = Resolution::new(entry, ability, legal, None);
        let mut game = Game::new(&mut self.s, &self.t, &mut self.x.events);
        let flow = crate::facade::interpret::resolve(&mut game, &mut resolution);
        assert!(resolution.question.is_none());
        assert_eq!(crate::facade::interpret::finish(&mut game, flow), Ok(false));
        self.refresh();
    }

    /// Whether the events since the last drain say `player` left the game.
    fn left_game(&mut self, player: Seat) -> bool {
        (self.x.events.drain().into_iter())
            .any(|e| matches!(e, Event::LeftGame { player: p, .. } if p == player))
    }
}

/// CR 800.4a: Alex (P0) casts Mind Control on Bianca's (P1) creature. If Alex leaves the game,
/// so does Mind Control, and the creature reverts to Bianca's control.
#[test]
fn when_the_mind_control_player_leaves_the_creature_reverts_to_its_owner() {
    let mut g = pod(4);
    let bear = g.put(Seat::P1, "Test Bear");
    let aura = g.put(Seat::P0, "Test Mind Control");
    g.s.board().attach(aura, bear);
    g.refresh();
    assert_eq!(g.s.controller(bear), Seat::P0);
    g.concede(Seat::P0);
    assert!(g.left_game(Seat::P0));
    assert_eq!(g.s.outcome(), None);
    assert!(!g.s.players().contains(Seat::P0));
    assert_eq!(g.zone(aura), Zone::Nowhere);
    assert_eq!(g.zone(bear), Zone::Battlefield);
    assert_eq!(g.s.controller(bear), Seat::P1);
    // Every card P0 owned has left the game.
    for zone in [Zone::Library, Zone::Hand, Zone::Battlefield] {
        assert!(g.s.zone(ZoneKey::Of(Seat::P0, zone)).is_empty(), "{zone:?}");
    }
}

/// CR 800.4a: if, instead, Bianca leaves the game, so does her creature, and Mind Control is
/// put into Alex's graveyard.
#[test]
fn when_the_creatures_owner_leaves_mind_control_goes_to_the_graveyard() {
    let mut g = pod(4);
    let bear = g.put(Seat::P1, "Test Bear");
    let aura = g.put(Seat::P0, "Test Mind Control");
    g.s.board().attach(aura, bear);
    g.refresh();
    g.concede(Seat::P1);
    assert_eq!(g.zone(bear), Zone::Nowhere);
    // State-based actions put the Aura attached to nothing into its owner's graveyard.
    g.decide();
    assert_eq!(g.zone(aura), Zone::Graveyard);
    assert!(
        g.s.zone(ZoneKey::Of(Seat::P0, Zone::Graveyard))
            .contains(aura)
    );
}

/// CR 800.4a: Alex casts Act of Treason on Bianca's creature. If Alex leaves the game, the
/// control-changing effect ends and the creature reverts to Bianca's control.
#[test]
fn when_the_act_of_treason_player_leaves_the_control_change_ends() {
    let mut g = pod(4);
    let bear = g.put(Seat::P1, "Test Bear");
    let source = g.put(Seat::P0, "Test Land");
    g.resolve(source, &TREASON, bear);
    assert_eq!(g.s.controller(bear), Seat::P0);
    g.concede(Seat::P0);
    assert_eq!(g.zone(bear), Zone::Battlefield);
    assert_eq!(g.s.controller(bear), Seat::P1);
    assert_eq!(g.s.object(bear).owner(), Some(Seat::P1));
}

/// CR 800.4a: Alex casts Bribery, putting a creature from Bianca's library onto the battlefield
/// under Alex's control. If Bianca leaves the game, the creature leaves too; if Alex leaves,
/// it is exiled.
#[test]
fn a_bribed_creature_leaves_with_its_owner_and_is_exiled_with_its_controller() {
    for (leaver, zone) in [(Seat::P1, Zone::Nowhere), (Seat::P0, Zone::Exile)] {
        let mut g = pod(4);
        let angel = g.put(Seat::P1, "Test Bear");
        // It entered the battlefield under P0's control.
        g.s.board().set_controller(angel, Seat::P0);
        g.refresh();
        assert_eq!(g.s.controller(angel), Seat::P0);
        g.concede(leaver);
        assert_eq!(g.zone(angel), zone, "when {leaver:?} leaves");
        if zone == Zone::Exile {
            assert!(g.s.zone(ZoneKey::Of(Seat::P1, Zone::Exile)).contains(angel));
        }
    }
}

/// CR 800.4a: Alex controls Genesis Chamber, whose Myr tokens are created by each entering
/// creature's controller. If Alex leaves, the Myr tokens Alex created leave, and those other
/// players created stay.
#[test]
fn tokens_leave_with_the_player_who_created_them() {
    let mut g = pod(4);
    let chamber = g.put(Seat::P0, "Test Chamber");
    let myr = g.t.index_named::<LargeCardIx>("Test Myr").unwrap();
    let mut board = g.s.board();
    let alex_myr = board
        .place_token(Seat::P0, myr, FaceIx::FRONT, &[])
        .unwrap();
    let carol_myr = board
        .place_token(Seat::P2, myr, FaceIx::FRONT, &[])
        .unwrap();
    g.refresh();
    g.concede(Seat::P0);
    assert_eq!(g.zone(chamber), Zone::Nowhere);
    assert_eq!(g.zone(alex_myr), Zone::Nowhere);
    assert_eq!(g.zone(carol_myr), Zone::Battlefield);
    assert_eq!(g.s.controller(carol_myr), Seat::P2);
}

/// CR 800.4j: the active player leaves during their turn. The turn goes on without an active
/// player: the next player in turn order receives priority, and the next turn is theirs
/// (CR 800.4k: the departed player's turns don't begin).
#[test]
fn a_turn_whose_active_player_leaves_goes_on_and_the_next_player_takes_the_next_turn() {
    let mut g = pod(4);
    assert_eq!(g.s.turn().priority(), Seat::P0);
    g.concede(Seat::P0);
    assert_eq!(g.s.turn().active(), Seat::P0);
    assert_eq!(g.s.turn().priority(), Seat::P1);
    // A player who would only pass is not asked, so the first decision may be a later
    // player's, but never the departed player's.
    let d = g.decide();
    assert_eq!(d.kind, DecisionKind::Priority);
    assert_ne!(d.player, Seat::P0);
    // Everyone left passes until the next turn begins: the turns' first steps say whose turn
    // each was.
    let mut actives = Vec::new();
    for _ in 0..200 {
        for e in g.x.events.drain() {
            if let Event::StepBegins { turn, active, .. } = e
                && actives.last() != Some(&(turn, active))
            {
                actives.push((turn, active));
            }
        }
        if g.s.turn().number() > 1 {
            break;
        }
        let d = g.decide();
        assert_ne!(d.player, Seat::P0, "a decision for the player who left");
        crate::facade::apply(
            &mut g.s,
            &g.t,
            &mut g.x,
            &mut Replay,
            crate::facade::Choice(0),
        );
    }
    let next = actives.iter().find(|&&(turn, _)| turn == 2);
    assert_eq!(next, Some(&(2, Seat::P1)), "{actives:?}");
    assert!(
        actives
            .iter()
            .all(|&(turn, active)| turn == 1 || active != Seat::P0),
        "a turn of the player who left began: {actives:?}"
    );
}

/// CR 104.2a: "A player still in the game wins the game if that player's opponents have all
/// left the game." The players leave one at a time; the game goes on until one is left. Six
/// seats go through the same path.
#[test]
fn the_last_player_left_wins() {
    for seats in [4, 6] {
        let mut g = pod(seats);
        let order: Vec<Seat> = Seat::ALL[1..seats].to_vec();
        for (i, &player) in order.iter().enumerate() {
            g.concede(player);
            let last = i + 1 == order.len();
            if !last {
                assert_eq!(g.s.outcome(), None, "{seats} seats, after {player:?}");
                assert_eq!(g.s.players().count() as usize, seats - i - 1);
            }
        }
        assert_eq!(g.s.outcome(), Some(Outcome::Win(Seat::P0)), "{seats} seats");
    }
}

/// CR 104.4a: "If all the players remaining in a game lose simultaneously, the game is a draw."
/// After one player has left, the two still in the game lose at once.
#[test]
fn everyone_left_losing_at_once_is_a_draw() {
    let mut g = pod(3);
    g.concede(Seat::P1);
    assert_eq!(g.s.outcome(), None);
    g.s.board().set_life(Seat::P0, 0);
    g.s.board().set_life(Seat::P2, 0);
    let ended = next(&mut g.s, &g.t, &mut g.x, &mut Replay);
    assert!(matches!(ended, Step::Over(_)), "{ended:?}");
    assert_eq!(g.s.outcome(), Some(Outcome::Draw));
}

/// A game of two ends the moment one player loses, and nobody leaves it.
#[test]
fn a_game_of_two_ends_when_one_player_concedes() {
    let mut g = pod(2);
    g.concede(Seat::P1);
    assert_eq!(g.s.outcome(), Some(Outcome::Win(Seat::P0)));
    assert!(!g.left_game(Seat::P1));
    assert_eq!(g.s.players().count(), 2);
}
