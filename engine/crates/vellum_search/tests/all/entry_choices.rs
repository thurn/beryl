//! The rollout policy's answers to devour's and exploit's sacrifice choice: it sacrifices
//! only its own creature tokens with power 1 or less, and keeps every other creature.

use vellum_engine::card::{
    Ability, CardDef, CardShape, Effect, Face, KeywordEffect, ManaCost, Purpose, Trigger, Types,
};
use vellum_engine::event::Sink;
use vellum_engine::state::CounterKind;
use vellum_engine::zone::Place;
use vellum_engine::{
    CardTable, Choice, DecisionKind, Decklist, Format, GameTable, Opt, Profile, Replay, Scratch,
    Seat, Slot, State, Step, Zone, ZoneKey, apply, next, observe,
};
use vellum_search::RolloutPolicy;

static BEAR: CardDef = CardDef {
    name: "Test Bear",
    shape: CardShape::Single,
    tokens: &[],
    faces: &[Face::EMPTY
        .cost(ManaCost::NONE)
        .types(Types::CREATURE)
        .power_toughness(2, 2)],
};
/// A nontoken 1/1, which the policy keeps though its power is 1.
static ELF: CardDef = CardDef {
    name: "Test Elf",
    shape: CardShape::Single,
    tokens: &[],
    faces: &[Face::EMPTY
        .cost(ManaCost::NONE)
        .types(Types::CREATURE)
        .power_toughness(1, 1)],
};
static SERVO: CardDef = CardDef {
    name: "Test Servo",
    shape: CardShape::Single,
    tokens: &[],
    faces: &[Face::EMPTY
        .types(Types::ARTIFACT.union(Types::CREATURE))
        .power_toughness(1, 1)],
};
static GOLEM: CardDef = CardDef {
    name: "Test Golem",
    shape: CardShape::Single,
    tokens: &[],
    faces: &[Face::EMPTY
        .types(Types::ARTIFACT.union(Types::CREATURE))
        .power_toughness(2, 2)],
};
static TWO_SERVOS: Effect = Effect::Keyword(&KeywordEffect::Fabricate {
    count: 2,
    token: &SERVO,
});
static ONE_GOLEM: Effect = Effect::Keyword(&KeywordEffect::Fabricate {
    count: 1,
    token: &GOLEM,
});
/// A 0/1 with fabricate 2, whose controller here always takes the 1/1 tokens.
static SERVO_MAKER: CardDef = CardDef {
    name: "Test Servo Maker",
    shape: CardShape::Single,
    tokens: &[&SERVO],
    faces: &[Face::EMPTY
        .cost(ManaCost::NONE)
        .types(Types::CREATURE)
        .power_toughness(0, 1)
        .abilities(&[Ability::triggered(&Trigger::ENTERS).effect(&TWO_SERVOS)])],
};
/// A 0/1 that makes a 2/2 token the same way: a token with power 2, which the policy keeps.
static GOLEM_MAKER: CardDef = CardDef {
    name: "Test Golem Maker",
    shape: CardShape::Single,
    tokens: &[&GOLEM],
    faces: &[Face::EMPTY
        .cost(ManaCost::NONE)
        .types(Types::CREATURE)
        .power_toughness(0, 1)
        .abilities(&[Ability::triggered(&Trigger::ENTERS).effect(&ONE_GOLEM)])],
};
static DEVOURER: CardDef = CardDef {
    name: "Test Devourer",
    shape: CardShape::Single,
    tokens: &[],
    faces: &[Face::EMPTY
        .cost(ManaCost::NONE)
        .types(Types::CREATURE)
        .power_toughness(0, 1)
        .abilities(&[Ability::devour(2)])],
};
static EXPLOITER: CardDef = CardDef {
    name: "Test Exploiter",
    shape: CardShape::Single,
    tokens: &[],
    faces: &[Face::EMPTY
        .cost(ManaCost::NONE)
        .types(Types::CREATURE)
        .power_toughness(2, 2)
        .abilities(&[Ability::exploit()])],
};
static WASTE: CardDef = CardDef {
    name: "Test Waste",
    shape: CardShape::Single,
    tokens: &[],
    faces: &[Face::EMPTY.types(Types::LAND)],
};

static CARDS: CardTable = CardTable::new(&[
    &BEAR,
    &ELF,
    &SERVO_MAKER,
    &GOLEM_MAKER,
    &DEVOURER,
    &EXPLOITER,
    &WASTE,
]);
const DECK: &Decklist = &[
    (1, "Test Bear"),
    (1, "Test Elf"),
    (1, "Test Servo Maker"),
    (1, "Test Golem Maker"),
    (1, "Test Devourer"),
    (1, "Test Exploiter"),
    (34, "Test Waste"),
];

fn named(t: &GameTable, s: &State, player: Seat, zone: Zone, name: &str) -> Vec<Slot> {
    let set = s.zone(ZoneKey::Of(player, zone));
    Slot::all()
        .filter(|&slot| set.contains(slot) && s.definition_name(t, slot) == name)
        .collect()
}

/// Plays a game in which the first player puts a bear and an elf onto the battlefield, casts
/// both token makers taking their tokens, then casts `eater`. The rollout policy answers every
/// sacrifice question. Returns the state once `eater` has entered and its question is
/// answered, with the number of sacrifice questions asked.
fn eat(eater: &str) -> (GameTable, State, Seat, usize) {
    let t = GameTable::new(Format::CONSTRUCTED, &CARDS, [DECK, DECK]).unwrap();
    let policy = RolloutPolicy::new(&t);
    let mut s = State::new(&t, 1, Profile::EXACT).unwrap();
    let mut x = Scratch::new();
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
    for name in [BEAR.name, ELF.name] {
        let card = [Zone::Hand, Zone::Library]
            .into_iter()
            .find_map(|zone| named(&t, &s, me, zone, name).first().copied())
            .unwrap();
        s.move_object(&mut Sink::off(), card, Zone::Battlefield, Place::Top)
            .unwrap();
    }
    for name in [SERVO_MAKER.name, GOLEM_MAKER.name, eater] {
        let card = named(&t, &s, me, Zone::Library, name)
            .first()
            .copied()
            .or_else(|| named(&t, &s, me, Zone::Hand, name).first().copied())
            .unwrap();
        s.move_object(&mut Sink::off(), card, Zone::Hand, Place::Top)
            .unwrap();
    }
    let mut to_cast = vec![SERVO_MAKER.name, GOLEM_MAKER.name, eater];
    let mut asked = 0;
    for _ in 0..200 {
        let Step::Decide(d) = next(&mut s, &t, &mut x, &mut Replay) else {
            panic!("the game ended");
        };
        let choice = if d.prompt.purpose == Purpose::Sacrifice {
            asked += 1;
            policy.choose(&t, observe(&s, &t, &mut x, d.decider), &d)
        } else if d.prompt.purpose == Purpose::Fabricate {
            // No: the tokens.
            (0..d.len())
                .map(|i| Choice(i as u16))
                .find(|&c| d.candidates.option(c) == Some(Opt::No))
                .unwrap()
        } else if d.kind == DecisionKind::Priority && d.player == me && s.stack().is_empty() {
            let Some(&name) = to_cast.first() else {
                break;
            };
            let cast = (0..d.len()).map(|i| Choice(i as u16)).find(|&c| {
                matches!(d.candidates.option(c), Some(Opt::Cast { slot, .. })
                    if s.definition_name(&t, slot) == name)
            });
            if cast.is_some() {
                to_cast.remove(0);
            }
            cast.unwrap_or_else(|| panic!("{name} is not castable: {d:?}"))
        } else {
            Choice(0)
        };
        apply(&mut s, &t, &mut x, &mut Replay, choice);
    }
    (t, s, me, asked)
}

/// Devour sacrifices both 1/1 Servo tokens and keeps the 2/2 token, the nontoken 1/1, the
/// bear and the token makers, so it enters with four counters.
#[test]
fn a_rollout_devours_only_small_creature_tokens() {
    let (t, s, me, asked) = eat(DEVOURER.name);
    assert!(asked >= 1);
    let count = |name| named(&t, &s, me, Zone::Battlefield, name).len();
    assert_eq!(count(SERVO.name), 0);
    for name in [
        GOLEM.name,
        ELF.name,
        BEAR.name,
        SERVO_MAKER.name,
        GOLEM_MAKER.name,
    ] {
        assert_eq!(count(name), 1, "{name} was kept");
    }
    let devourer = named(&t, &s, me, Zone::Battlefield, DEVOURER.name)[0];
    assert_eq!(u32::from(s.counters_of(devourer, CounterKind::PlusOne)), 4);
}

/// Exploit sacrifices one of the 1/1 Servo tokens and nothing else.
#[test]
fn a_rollout_exploits_only_a_small_creature_token() {
    let (t, s, me, asked) = eat(EXPLOITER.name);
    assert_eq!(asked, 1);
    let count = |name| named(&t, &s, me, Zone::Battlefield, name).len();
    assert_eq!(count(SERVO.name), 1);
    for name in [
        GOLEM.name,
        ELF.name,
        BEAR.name,
        SERVO_MAKER.name,
        GOLEM_MAKER.name,
        EXPLOITER.name,
    ] {
        assert_eq!(count(name), 1, "{name} was kept");
    }
}
