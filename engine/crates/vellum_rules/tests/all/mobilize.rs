//! Mobilize creates attackers without declaring them, then sacrifices them.

use vellum_card::effect::build::{gain_life, sequence, you};
use vellum_card::{
    Ability, CardDef, Colors, Face, Subtype, SubtypeWords, Subtypes, Trigger, Types,
};
use vellum_kernel::layout::Layout;

use super::LAND;
use super::cast::Game;
use crate::facade::profile::Breakpoint;
use crate::facade::state::{CounterKind, Zone};
use crate::facade::{
    CardTable, Choice, Decision, DecisionKind, GameTable, Opt, Profile, Replay, Scratch, State,
    Step, TurnStep, apply, next,
};

static WARRIOR: CardDef = vellum_card::definition::card(
    "Test Warrior Token",
    &[Face {
        types: Types::CREATURE,
        colors: Colors::RED,
        subtypes: SubtypeWords::new(Subtypes::of(&[Subtype::Warrior])),
        power: Some(1),
        toughness: Some(1),
        // This trigger must not fire when the tokens enter attacking.
        abilities: &[Ability::triggered(&Trigger::ATTACKS).effect(&gain_life(you(), 1))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

static MOBILIZER: CardDef = vellum_card::definition::card(
    "Test Mobilizer",
    &[Face {
        types: Types::CREATURE,
        power: Some(1),
        toughness: Some(3),
        abilities: &[
            Ability::mobilize(&sequence(&Ability::mobilize_steps(2, 1, &WARRIOR))),
            Ability::mobilize_sacrifice(),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
)
.creating(&[&WARRIOR]);

static WALKER: CardDef = vellum_card::definition::card(
    "Test Defender",
    &[Face {
        types: Types::PLANESWALKER,
        loyalty: Some(3),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

fn game(with_walker: bool) -> Game {
    static CARDS: CardTable = CardTable::new(&[&LAND, &MOBILIZER, &WALKER]);
    let deck = &[(12, LAND.name), (2, MOBILIZER.name), (2, WALKER.name)];
    let mut g = Game::with(&CARDS, deck, Profile::EXACT);
    g.give(g.me, MOBILIZER.name, Zone::Battlefield);
    if with_walker {
        g.give(g.them, WALKER.name, Zone::Battlefield);
    }
    g
}

fn at_step<L: Layout>(s: &mut State<L>, step: TurnStep) {
    s.set_profile(Profile {
        breakpoint: Some(Breakpoint {
            turn: s.turn().number(),
            step,
        }),
        ..Profile::EXACT
    });
}

fn decision<L: Layout>(s: &mut State<L>, t: &GameTable, x: &mut Scratch<L>) -> Decision<L> {
    let Step::Decide(d) = next(s, t, x, &mut Replay) else {
        panic!("the game ended before the breakpoint");
    };
    d
}

fn answer<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    x: &mut Scratch<L>,
    d: &Decision<L>,
    opt: Opt<L>,
) {
    let choice = (0..d.len())
        .map(|i| Choice(u16::try_from(i).unwrap()))
        .find(|&i| d.candidates.option(i) == Some(opt))
        .unwrap_or_else(|| panic!("{opt:?} not offered in {d:?}"));
    apply(s, t, x, &mut Replay, choice);
}

fn play_mobilize<L: Layout>(s: &mut State<L>, t: &GameTable) {
    let active = s.turn().active();
    let defender = s.next_player(active);
    let mobilizer = s.battlefield()[0];
    let walker = s.battlefield().get(1).copied();
    let mut x = Scratch::new();
    let mut aimed = Vec::new();
    at_step(s, TurnStep::PostcombatMain);
    loop {
        let d = decision(s, t, &mut x);
        let opt = match d.kind {
            DecisionKind::Attacker => Opt::attack(mobilizer),
            DecisionKind::AttackTarget if d.about.contains(mobilizer) => Opt::Defender(None),
            DecisionKind::AttackTarget => {
                let token = d.about.sole().expect("the prompt applies to one token");
                assert!(!aimed.contains(&token));
                aimed.push(token);
                Opt::Defender(if aimed.len() == 1 { None } else { walker })
            }
            DecisionKind::Priority if s.turn().step() == TurnStep::PostcombatMain => break,
            _ => panic!("unexpected decision {d:?}"),
        };
        answer(s, t, &mut x, &d, opt);
    }
    let warriors = |s: &State<L>| {
        s.battlefield()
            .iter()
            .copied()
            .filter(|&slot| s.definition_name(t, slot) == WARRIOR.name)
            .map(|slot| {
                assert!(s.object(slot).is_tapped());
                assert_eq!(s.colors(t, slot), Colors::RED);
                assert_eq!(s.power(t, slot), L::Pt::from(1_i8));
                assert_eq!(s.toughness(t, slot), L::Pt::from(1_i8));
                assert!(
                    s.copiable(slot)
                        .subtypes(t)
                        .contains(t.subtypes(), Subtype::Warrior)
                );
                assert_eq!(s.multiplicity(slot), 1, "the sacrifice tracks each token");
            })
            .count()
    };
    assert_eq!(warriors(s), 2);
    assert_eq!(s.player(active).life(), L::Life::from(20_i16));
    if let Some(walker) = walker {
        assert_eq!(aimed.len(), 2);
        assert_eq!(s.player(defender).life(), L::Life::from(18_i16));
        assert_eq!(
            s.counters_of(walker, CounterKind::Loyalty),
            L::Count::from(2_u8)
        );
    } else {
        assert!(aimed.is_empty());
        assert_eq!(s.player(defender).life(), L::Life::from(17_i16));
    }

    at_step(s, TurnStep::End);
    loop {
        let d = decision(s, t, &mut x);
        if s.turn().step() == TurnStep::End && s.stack().is_empty() {
            break;
        }
        answer(s, t, &mut x, &d, Opt::Pass);
    }
    assert_eq!(warriors(s), 0);
}

#[test]
fn mobilize_aims_each_token_then_sacrifices_the_survivors() {
    let mut g = game(true);
    let mut large = g.s.widen();
    play_mobilize(&mut g.s, &g.t);
    play_mobilize(&mut large, &g.t);
}

#[test]
fn mobilize_with_one_defender_needs_no_aim_and_carries_each_token() {
    let mut g = game(false);
    let mut large = g.s.widen();
    play_mobilize(&mut g.s, &g.t);
    play_mobilize(&mut large, &g.t);
}
