//! The rollout policy's answer to an effect that has a player sacrifice a number of
//! permanents of their choice (`Effect::SacrificeChosen`), as annihilator does: it keeps its
//! lands longest.

use vellum_engine::card::{
    Ability, Amount, CardDef, CardShape, CastTerms, Cost, CostPart, Duration, Effect, Face,
    ObjectAbility, Objects, Players, Prompt, Purpose, Types,
};
use vellum_engine::event::Sink;
use vellum_engine::filter::Filter;
use vellum_engine::state::CounterKind;
use vellum_engine::two_player::TwoPlayerSeat as _;
use vellum_engine::zone::Place;
use vellum_engine::{
    CardTable, Choice, DecisionKind, Decklist, Format, GameTable, Opt, Profile, Replay, Scratch,
    Seat, Slot, State, Step, Zone, ZoneKey, apply, next, observe,
};
use vellum_scenario::{Action, Live, P0, P1, Scenario};
use vellum_search::RolloutPolicy;

/// "{0}: Each opponent sacrifices three permanents of their choice."
static EDICT: CardDef = CardDef {
    name: "Test Edict",
    shape: CardShape::Single,
    tokens: &[],
    faces: &[Face::EMPTY
        .cost(vellum_engine::card::ManaCost::NONE)
        .types(Types::ARTIFACT)
        .abilities(&[
            Ability::activated(Cost::NONE).effect(&Effect::SacrificeChosen {
                player: Players::EachOpponent,
                filter: Filter::Any,
                count: Amount::Fixed(3),
                distinct_types: Types::NONE,
                other: false,
            }),
        ])],
};
static BEAR: CardDef = CardDef {
    name: "Test Bear",
    shape: CardShape::Single,
    tokens: &[],
    faces: &[Face::EMPTY
        .cost(vellum_engine::card::ManaCost::NONE)
        .types(Types::CREATURE)
        .power_toughness(2, 2)],
};
static WASTE: CardDef = CardDef {
    name: "Test Waste",
    shape: CardShape::Single,
    tokens: &[],
    faces: &[Face::EMPTY.types(Types::LAND)],
};

static CARDS: CardTable = CardTable::new(&[&EDICT, &BEAR, &WASTE]);
const DECK: &Decklist = &[(1, "Test Edict"), (4, "Test Bear"), (35, "Test Waste")];

/// Of four lands and two creatures, a rollout seat told to sacrifice three gives up both
/// creatures and one land.
#[test]
fn a_rollout_sacrifices_its_lands_last() {
    let t = GameTable::new(Format::CONSTRUCTED, &CARDS, [DECK, DECK]).unwrap();
    let policy = RolloutPolicy::new(&t);
    let mut s = State::new(&t, 1, Profile::EXACT).unwrap();
    let mut x = Scratch::new();
    // Both players keep, up to the first priority.
    let me = loop {
        let Step::Decide(d) = next(&mut s, &t, &mut x, &mut Replay) else {
            panic!("the game ended before it began");
        };
        if d.kind == DecisionKind::Priority {
            break d.player;
        }
        let keep = (0..d.len())
            .map(|i| Choice(i as u16))
            .find(|&c| d.candidates.option(c) == Some(Opt::Keep))
            .unwrap_or(Choice(0));
        apply(&mut s, &t, &mut x, &mut Replay, keep);
    };
    let them = me.opponent();
    let named = |s: &State, player: Seat, zone, name: &str| -> Vec<Slot> {
        let set = s.zone(ZoneKey::Of(player, zone));
        Slot::all()
            .filter(|&slot| set.contains(slot) && s.definition_name(&t, slot) == name)
            .collect()
    };
    let onto_battlefield = |s: &mut State, player, name, n| {
        let cards = [Zone::Hand, Zone::Library]
            .into_iter()
            .flat_map(|zone| named(s, player, zone, name))
            .take(n)
            .collect::<Vec<_>>();
        assert_eq!(cards.len(), n);
        for card in cards {
            s.move_object(&mut Sink::off(), card, Zone::Battlefield, Place::Top)
                .unwrap();
        }
    };
    onto_battlefield(&mut s, me, EDICT.name, 1);
    onto_battlefield(&mut s, them, WASTE.name, 4);
    onto_battlefield(&mut s, them, BEAR.name, 2);
    let edict = named(&s, me, Zone::Battlefield, EDICT.name)[0];

    let (mut activated, mut picks) = (false, 0);
    for _ in 0..50 {
        let Step::Decide(d) = next(&mut s, &t, &mut x, &mut Replay) else {
            panic!("the game ended");
        };
        let choice = if d.prompt.purpose == Purpose::Sacrifice {
            assert_eq!(d.player, them);
            picks += 1;
            policy.choose(&t, observe(&s, &t, &mut x, d.decider), &d)
        } else if picks > 0 {
            break;
        } else {
            let activate = Opt::Activate {
                slot: edict,
                ability: ObjectAbility::own(0),
            };
            let wanted = (0..d.len())
                .map(|i| Choice(i as u16))
                .find(|&c| !activated && d.candidates.option(c) == Some(activate));
            activated |= wanted.is_some();
            wanted.unwrap_or(Choice(0))
        };
        apply(&mut s, &t, &mut x, &mut Replay, choice);
    }
    // The third, among interchangeable lands alone, has one answer and is made unasked.
    assert_eq!(picks, 2);
    assert!(named(&s, them, Zone::Battlefield, BEAR.name).is_empty());
    assert_eq!(named(&s, them, Zone::Battlefield, WASTE.name).len(), 3);
}

static EXILE_PLAYER: CardDef = CardDef {
    name: "Test Exile Player",
    shape: CardShape::Single,
    tokens: &[],
    faces: &[Face::EMPTY
        .cost(vellum_engine::card::ManaCost::NONE)
        .types(Types::CREATURE)
        .power_toughness(3, 2)
        .abilities(&[
            Ability::activated(Cost::of_parts(&[CostPart::SACRIFICE])).effect(&Effect::Sequence(
                &[
                    Effect::Choose {
                        player: Players::You,
                        among: Objects::All {
                            zone: Zone::Exile,
                            filter: Filter::All(&[
                                Filter::Owned(&Players::EachOpponent),
                                Filter::WithCounter(CounterKind::Void),
                            ]),
                        },
                        prompt: Prompt::new(Purpose::Choose),
                        optional: false,
                        hidden: false,
                    },
                    Effect::PermitCast {
                        player: Players::You,
                        cards: Objects::Those,
                        duration: Duration::EndOfTurn,
                        terms: CastTerms::PLAIN.played().free(),
                    },
                ],
            )),
        ])],
};

#[test]
fn a_rollout_keeps_the_creature_when_it_cannot_play_an_exiled_card() {
    static CARDS: CardTable = CardTable::new(&[&WASTE, &EXILE_PLAYER]);
    const SCENARIO: Scenario = Scenario::new("an exile play ability with no card to choose")
        .battlefield(P0, &["Test Exile Player"])
        .library(P0, &["Test Waste"; 8])
        .library(P1, &["Test Waste"; 8]);
    let mut live = Live::new(&CARDS, &SCENARIO).unwrap();
    let Step::Decide(decision) = live.position(Action::pass(P0)).unwrap() else {
        panic!("expected priority");
    };
    assert!((0..decision.len()).any(|i| {
        matches!(
            decision.candidates.option(Choice(i as u16)),
            Some(Opt::Activate { .. })
        )
    }));
    let t = live.table();
    let choice = RolloutPolicy::new(t).choose(
        t,
        vellum_engine::Observation::new(live.state(), P0),
        &decision,
    );
    assert_eq!(decision.candidates.option(choice), Some(Opt::Pass));
}
