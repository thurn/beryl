//! Rollout policy for a repeatable creature return with a defensive payoff.

use std::sync::LazyLock;

use vellum_cards::{CARDS, names};
use vellum_engine::card::{
    Ability, Amount, CardDef, Cost, Face, ManaColor, ManaSet, Objects, Players, Types,
};
use vellum_engine::filter::Filter;
use vellum_engine::rng::SplitMix64;
use vellum_engine::{CardTable, Opt, Profile, Replay, Scratch, Seat, Step, Zone, next};
use vellum_scenario::{P0, P1, Scenario};
use vellum_search::{RolloutPolicy, Softmax, rollout_to, soft_rollout_to};

const RAMP_MANA: Ability = Ability::mana_of(
    Cost::TAP,
    &[const {
        let mut green = Ability::tap_for_mana(ManaSet::one(ManaColor::Green)).product()[0];
        green.amount = Amount::Count(&Objects::InZoneOf {
            zone: Zone::Battlefield,
            players: &Players::You,
            filter: Filter::Types(Types::CREATURE),
        });
        green
    }],
);
static RAMP_FACE: Face = Face::EMPTY
    .named(names::GAEAS_CRADLE)
    .types(Types::LAND)
    .abilities(&[RAMP_MANA]);

/// Use the counting mana fixture until the land joins the registry.
static RAMP_LAND: CardDef = RAMP_FACE.card();

static RAMP_CARDS: &[&CardDef] = &[&RAMP_LAND];
static WITH_RAMP_LAND: LazyLock<CardTable> =
    LazyLock::new(|| CardTable::overriding(&CARDS, RAMP_CARDS));

#[test]
fn rollouts_keep_their_creatures_with_sabertooth_and_cradle() {
    let cards: &'static CardTable = if CARDS.get(names::GAEAS_CRADLE).is_some() {
        &CARDS
    } else {
        &WITH_RAMP_LAND
    };
    let scenario = Scenario::new("Cradle can pay for multiple returns to hand")
        .battlefield(
            P0,
            &[
                names::TEMUR_SABERTOOTH,
                names::GRIZZLY_BEARS,
                names::GRIZZLY_BEARS,
                names::GRIZZLY_BEARS,
                names::GAEAS_CRADLE,
                names::FOREST,
                names::FOREST,
            ],
        )
        .library(P0, &[names::FOREST; 4])
        .library(P1, &[names::ISLAND; 4]);

    for seed in 0..4 {
        let (table, mut start) = vellum_scenario::position(cards, &scenario.seed(seed)).unwrap();
        start.set_profile(Profile::SMART);
        let policy = RolloutPolicy::new(&table);
        let mut greedy = start;
        let mut scratch = Scratch::new();
        let Step::Decide(first) = next(&mut greedy, &table, &mut scratch, &mut Replay) else {
            panic!("expected priority with an affordable activation");
        };
        assert!(first.candidates.options().any(|option| {
            matches!(option, Opt::Activate { slot, .. }
                if greedy.definition_name(&table, slot) == names::TEMUR_SABERTOOTH)
        }));
        assert_eq!(
            rollout_to(&mut greedy, &table, &mut scratch, &policy, 2),
            None
        );
        let mut rng = SplitMix64::new(seed);
        let mut soft = Softmax {
            rng: &mut rng,
            temperature: 20.0,
        };
        assert_eq!(
            soft_rollout_to(
                &mut start,
                &table,
                &mut Scratch::new(),
                &policy,
                &mut soft,
                2
            ),
            None
        );
        for result in [&greedy, &start] {
            let bears_in_play = result
                .battlefield()
                .iter()
                .copied()
                .filter(|&slot| {
                    result.controller(slot) == Seat::P0
                        && result.definition_name(&table, slot) == names::GRIZZLY_BEARS
                })
                .count();
            assert_eq!(bears_in_play, 3, "seed {seed}");
            assert!(
                result
                    .zone(vellum_engine::ZoneKey::Of(Seat::P0, Zone::Hand))
                    .all(|slot| result.definition_name(&table, slot) != names::GRIZZLY_BEARS),
                "seed {seed}: rollout returned a creature without a threat"
            );
        }
    }
}
