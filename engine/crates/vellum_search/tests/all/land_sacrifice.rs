//! The rollout policy's score for an activated ability whose cost sacrifices a land: 0, so a
//! rollout never sacrifices its lands for a little life, unless the activating player controls
//! a permanent that triggers when they sacrifice a land.

use std::sync::LazyLock;

use vellum_cards::{CARDS, names};
use vellum_engine::card::{
    Ability, Amount, CardDef, CardShape, Cost, CostPart, Effect, Face, ManaCost, Players, Subject,
    Trigger, Types,
};
use vellum_engine::filter::Filter;
use vellum_engine::{
    CardTable, Choice, Format, GameTable, Opt, Profile, Replay, Scratch, Seat, State, Step,
    TurnStep, Zone, next, observe,
};
use vellum_search::RolloutPolicy;

const LANDS: Filter = Filter::Types(Types::LAND);

/// "Sacrifice a land: You gain 2 life."
static ORB: CardDef = CardDef {
    name: "Test Land Orb",
    shape: CardShape::Single,
    tokens: &[],
    faces: &[Face::EMPTY
        .cost(ManaCost::NONE)
        .types(Types::ARTIFACT)
        .abilities(&[
            Ability::activated(Cost::part(&CostPart::sacrifice(LANDS))).effect(&Effect::GainLife {
                player: Players::You,
                amount: Amount::Fixed(2),
            }),
        ])],
};

/// "Whenever you sacrifice a land, you gain 1 life."
static REWARD: CardDef = CardDef {
    name: "Test Land Reward",
    shape: CardShape::Single,
    tokens: &[],
    faces: &[Face::EMPTY
        .cost(ManaCost::NONE)
        .types(Types::ENCHANTMENT)
        .abilities(&[Ability::triggered(
            &const { Trigger::sacrifices(Players::You, Subject::A(LANDS)) },
        )
        .effect(&Effect::GainLife {
            player: Players::You,
            amount: Amount::Fixed(1),
        })])],
};

/// The policy's score for activating the Orb in the starting player's main phase, with three
/// Plains, and the Reward too when `rewarded`.
fn orb_score(rewarded: bool) -> i32 {
    static TEST_CARDS: &[&CardDef] = &[&ORB, &REWARD];
    static WITH_ORB: LazyLock<CardTable> =
        LazyLock::new(|| CardTable::overriding(&CARDS, TEST_CARDS));
    let deck = &[(1, ORB.name), (1, REWARD.name), (20, names::PLAINS)][..];
    let t = GameTable::new(Format::CONSTRUCTED, &WITH_ORB, [deck, deck]).unwrap();
    let mut s: State = State::new(&t, 0, Profile::SMART).unwrap();
    s.board().begin_at(3, Seat::P0, TurnStep::PrecombatMain);
    let mut plains = 0;
    for slot in s.library(Seat::P0).to_vec() {
        let name = s.definition_name(&t, slot);
        let placed = match name {
            n if n == ORB.name => true,
            n if n == REWARD.name => rewarded,
            n if n == names::PLAINS && plains < 3 => {
                plains += 1;
                true
            }
            _ => false,
        };
        if placed {
            s.board().place(slot, Zone::Battlefield).unwrap();
        }
    }
    let mut x = Scratch::new();
    let Step::Decide(d) = next(&mut s, &t, &mut x, &mut Replay) else {
        panic!("the game ended");
    };
    let policy = RolloutPolicy::new(&t);
    let obs = observe(&s, &t, &mut x, d.decider);
    let scores = policy.scores(&t, obs, &d);
    let activate = (0..d.len())
        .find(|&i| {
            matches!(
                d.candidates.option(Choice(i as u16)),
                Some(Opt::Activate { .. })
            )
        })
        .expect("the Orb's ability is offered");
    scores[activate].expect("the activation is scored")
}

#[test]
fn a_land_sacrifice_scores_zero_without_a_listener_and_as_any_activation_with_one() {
    assert_eq!(orb_score(false), 0);
    assert!(orb_score(true) > 0);
}
