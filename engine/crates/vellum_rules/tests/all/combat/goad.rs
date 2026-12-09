//! Goad (see CR 701.15), with test-only cards: a goaded creature attacks each combat if able
//! until the goading player's next turn, attacks a player other than each goader if able, and
//! has the requirements of every player who goaded it.
//!
//! The engine seats two players, so the defending player is always the opponent: a creature
//! one opponent goaded may attack that opponent, and the requirement to attack a player other
//! than a goader is one it can obey only when its own controller goaded it too.

use super::Game;
use crate::facade::card::{Ability, CardDef, Cost, Face, Objects, Players, RuleChange, Types};
use crate::facade::ids::{Seat, Slot};
use crate::facade::state::AttackTarget;
use crate::facade::{
    CardTable, Choice, Decision, DecisionKind, Decklist, GameTable, Opt, Replay, TurnStep, apply,
};
use vellum_card::{Effect, Filter, Governed, SpecIx, TargetSpec, When};
use vellum_kernel::format::Format;

static ANY_CREATURE: [TargetSpec; 1] = [TargetSpec::permanent(Filter::Types(Types::CREATURE))];
static GOAD_TARGET: Effect = Effect::Goad(Objects::Target(SpecIx::new(0)));
static MUST_ATTACK: RuleChange = RuleChange {
    players: Players::You,
    what: Governed::MustAttack(Objects::This),
    when: When::AsUsual,
};
static ONE_ATTACKER: RuleChange = RuleChange {
    players: Players::EachPlayer,
    what: Governed::CombatLimit {
        attackers: Some(1),
        blockers: None,
    },
    when: When::AsUsual,
};

macro_rules! creature {
    ($ident:ident, $name:literal, $abilities:expr) => {
        static $ident: CardDef = CardDef {
            name: $name,
            shape: vellum_card::definition::Shape::Single,
            faces: &[Face {
                types: Types::CREATURE,
                power: Some(1),
                toughness: Some(1),
                abilities: $abilities,
                has_mana_cost: true,
                ..Face::EMPTY
            }],
            tokens: &[],
        };
    };
}

creature!(
    GOADER,
    "Goader",
    // "{0}: Goad target creature."
    &[Ability::activated(Cost::NONE)
        .targeting(&ANY_CREATURE)
        .effect(&GOAD_TARGET)]
);
creature!(BEAR, "Bear", &[]);
// "This creature attacks each combat if able."
creature!(RECKLESS, "Reckless", &[Ability::rule_change(&MUST_ATTACK)]);
static WALKER: CardDef = CardDef {
    name: "Walker",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::PLANESWALKER,
        loyalty: Some(3),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};
/// "No more than one creature can attack each combat."
static ARBITER: CardDef = CardDef {
    name: "Arbiter",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::ARTIFACT,
        abilities: &[Ability::rule_change(&ONE_ATTACKER)],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static CARDS: CardTable =
    CardTable::new(&[&GOADER, &BEAR, &RECKLESS, &WALKER, &ARBITER, &crate::LAND]);

const DECK: &Decklist = &[
    (1, "Goader"),
    (1, "Bear"),
    (1, "Reckless"),
    (1, "Walker"),
    (1, "Arbiter"),
    (35, "Test Land"),
];

fn game() -> Game {
    let t = GameTable::new(Format::CONSTRUCTED, &CARDS, [DECK, DECK]).unwrap();
    Game::with_table(t, 7)
}

impl Game {
    /// Answers `d` with the first choice `pick` accepts.
    fn choose(&mut self, d: &Decision, pick: impl Fn(Option<Opt>, Option<Slot>) -> bool) {
        let i = (0..d.len() as u16)
            .find(|&i| {
                pick(
                    d.candidates.option(Choice(i)),
                    d.candidates.object(Choice(i)),
                )
            })
            .unwrap_or_else(|| panic!("nothing to pick in {d:?}"));
        apply(&mut self.s, &self.t, &mut self.x, &mut Replay, Choice(i));
    }

    /// Plays on to the next decision `stop` accepts: each player passes priority, declares no
    /// attackers or blockers and answers anything else with its first choice.
    fn play_until(&mut self, stop: impl Fn(&Game, &Decision) -> bool) -> Decision {
        loop {
            let d = self.decide();
            if stop(self, &d) {
                return d;
            }
            match d.kind {
                DecisionKind::Priority => self.choose(&d, |o, _| o == Some(Opt::Pass)),
                DecisionKind::Attacker | DecisionKind::Blocker => {
                    self.choose(&d, |o, _| o == Some(Opt::Done));
                }
                _ => apply(&mut self.s, &self.t, &mut self.x, &mut Replay, Choice(0)),
            }
        }
    }

    /// Plays on to `player`'s next declaration of attackers.
    fn attackers_of(&mut self, player: Seat) -> Decision {
        self.play_until(|g, d| d.kind == DecisionKind::Attacker && g.s.turn().active() == player)
    }

    /// Plays on to the first decision of `player`'s next declare attackers step: the
    /// declaration itself, or what comes after it where attacking is the one legal choice and
    /// the declaration was made without asking.
    fn combat_of(&mut self, player: Seat) -> Decision {
        self.play_until(|g, _| {
            g.s.turn().active() == player && g.s.turn().step() == TurnStep::DeclareAttackers
        })
    }

    /// Plays on to priority in `player`'s next precombat main phase.
    fn main_of(&mut self, player: Seat) {
        self.play_until(|g, d| {
            d.kind == DecisionKind::Priority
                && g.s.turn().active() == player
                && g.s.turn().step() == TurnStep::PrecombatMain
        });
    }

    /// The player with priority activates `goader`'s ability targeting `target`, and both
    /// players pass until it resolves.
    fn goad_with(&mut self, goader: Slot, target: Slot) {
        let d = self.expect(DecisionKind::Priority);
        self.choose(
            &d,
            |o, _| matches!(o, Some(Opt::Activate { slot, .. }) if slot == goader),
        );
        let d = self.decide();
        self.choose(&d, |_, object| object == Some(target));
        let stack = |g: &Game| g.s.stack().len();
        while stack(self) > 0 {
            let d = self.expect(DecisionKind::Priority);
            self.choose(&d, |o, _| o == Some(Opt::Pass));
        }
    }
}

/// Whether `d` lets the player declare no more attackers.
fn may_stop(d: &Decision) -> bool {
    (0..d.len() as u16).any(|i| d.candidates.option(Choice(i)) == Some(Opt::Done))
}

/// The creatures `d` offers to declare as attackers.
fn offered(d: &Decision) -> Vec<Slot> {
    (0..d.len() as u16)
        .filter_map(|i| match d.candidates.option(Choice(i)) {
            Some(Opt::Attack { slot, band: None }) => Some(slot),
            _ => None,
        })
        .collect()
}

/// A creature an opponent goaded must attack in its controller's next turn, and goading
/// lasts until the goading player's next turn: in the turn after that it may stay home
/// (see CR 701.15a, see CR 701.15b).
#[test]
fn a_goaded_creature_attacks_each_combat_until_the_goaders_next_turn() {
    let mut g = game();
    let (goading, goaded) = (g.attacker, g.defender());
    let card = g.put(goading, "Goader");
    let bear = g.put(goaded, "Bear");
    g.goad_with(card, bear);

    // Attacking is the one legal declaration, so it is made without asking.
    let d = g.combat_of(goaded);
    assert_ne!(d.kind, DecisionKind::Attacker, "{d:?}");
    assert!(g.s.object(bear).is_attacking());

    // The goading player's turn ends the goad, so in the next turn the bear may stay home.
    let d = g.attackers_of(goading);
    g.choose(&d, |o, _| o == Some(Opt::Done));
    let d = g.attackers_of(goaded);
    assert!(may_stop(&d), "{d:?}");
}

/// With two players the one defending player goaded the creature: it must attack, and may
/// attack that player or a planeswalker they control (see CR 701.15b).
#[test]
fn with_two_players_a_goaded_creature_must_attack_and_may_attack_the_goader() {
    let mut g = game();
    let (goading, goaded) = (g.attacker, g.defender());
    let card = g.put(goading, "Goader");
    let walker = g.put(goading, "Walker");
    let bear = g.put(goaded, "Bear");
    g.goad_with(card, bear);

    // The bear is declared without asking, and what it attacks is a choice.
    let d = g.combat_of(goaded);
    assert_eq!(d.kind, DecisionKind::AttackTarget, "{d:?}");
    let targets: Vec<Opt> = (0..d.len() as u16)
        .filter_map(|i| d.candidates.option(Choice(i)))
        .collect();
    assert_eq!(
        targets,
        vec![Opt::Defender(None), Opt::Defender(Some(walker))]
    );
}

/// A creature goaded by both players has the requirements of each (see CR 701.15c). Its
/// controller's goad requires it to attack a player other than its controller, which a
/// planeswalker is not, so it attacks the opponent. And it obeys more requirements by
/// attacking than a creature that only attacks each combat if able, so where only one
/// creature can attack, it is the one.
#[test]
fn a_creature_goaded_by_two_players_has_the_requirements_of_each() {
    let mut g = game();
    let (opponent, controller) = (g.attacker, g.defender());
    let theirs = g.put(opponent, "Goader");
    g.put(opponent, "Walker");
    g.put(opponent, "Arbiter");
    let own = g.put(controller, "Goader");
    let bear = g.put(controller, "Bear");
    let reckless = g.put(controller, "Reckless");
    g.goad_with(theirs, bear);

    g.main_of(controller);
    // Goaded by the opponent alone, the bear and the reckless creature each obey one
    // requirement by attacking, so either may be the one attacker.
    let d = crate::facade::combat::attack_decision(&g.s, &g.t, None).unwrap();
    let mut both = offered(&d);
    both.sort_unstable();
    let mut expected = vec![bear, reckless];
    expected.sort_unstable();
    assert_eq!(both, expected);

    g.goad_with(own, bear);
    // Goading it again has no effect (see CR 701.15d).
    g.goad_with(own, bear);
    let d = crate::facade::combat::attack_decision(&g.s, &g.t, None).unwrap();
    assert!(!may_stop(&d), "{d:?}");
    assert_eq!(offered(&d), vec![bear]);
    // The bear is declared without asking, and so is its target: the opponent, the one
    // target left.
    let d = g.combat_of(controller);
    assert_ne!(d.kind, DecisionKind::AttackTarget, "{d:?}");
    assert_eq!(
        g.s.object(bear).attack_target(),
        Some(AttackTarget::Player(opponent))
    );
}
