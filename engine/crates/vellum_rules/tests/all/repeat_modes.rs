//! Multikicker ([CR 702.33c]), entwine ([CR 702.42a]) and spree ([CR 702.172a]), each a way to
//! pay for a spell more than once or for more of its modes: the multikicker count and what it
//! counts on the spell, its permanent and its copy; an entwined spell following every mode in
//! printed order; and a spree spell paying for each mode it chose.
//!
//! [CR 702.33c]: https://yawgatog.com/resources/magic-rules/#R70233c
//! [CR 702.42a]: https://yawgatog.com/resources/magic-rules/#R70242a
//! [CR 702.172a]: https://yawgatog.com/resources/magic-rules/#R702172a

use vellum_card::effect::build::{draw, hand_of, if_then, you};
use vellum_card::{
    Amount, CastingKind, CastingOption, Castings, Condition, Effect, FaceIx, Modal, Mode, Objects,
    Players, Replacement, SpecIx, TargetSpec, mana,
};

use super::cast::{Game, ISLAND, cast};
use crate::facade::card::{Ability, CardDef, Face, ManaColor, Purpose, Types};
use crate::facade::state::{CounterKind, Zone, ZoneKey};
use crate::facade::{CardTable, Choice, Decision, DecisionKind, Decklist, Opt, Profile};

const TARGET: Objects = Objects::Target(SpecIx::new(0));
const KICKED: Condition = Condition::Paid(CastingKind::Kicker);

const fn gain(amount: Amount) -> Effect {
    Effect::GainLife {
        player: Players::You,
        amount,
    }
}

/// {1} Artifact: Multikicker {2}. It enters with a charge counter on it for each time it was
/// kicked (as Everflowing Chalice).
static CHALICE: CardDef = vellum_card::card(
    "Test Multikicker Chalice",
    &[Face {
        cost: mana("{1}"),
        types: Types::ARTIFACT,
        casting: &[CastingOption::Multikicker(mana("{2}"))],
        abilities: &[Ability::replacing(&Replacement::enters_with_counters(
            CounterKind::Charge,
            &Amount::TimesKicked,
        ))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

/// {1} Instant: Multikicker {1}. You gain 1 life for each time it was kicked. If it was kicked,
/// draw a card.
static GROWTH: CardDef = vellum_card::card(
    "Test Multikicker Growth",
    &[Face {
        cost: mana("{1}"),
        types: Types::INSTANT,
        casting: &[CastingOption::Multikicker(mana("{1}"))],
        abilities: &[Ability::spell().effect(&Effect::Sequence(&[
            gain(Amount::TimesKicked),
            if_then(KICKED, &draw(you(), 1)),
        ]))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

/// {0} Instant: Copy target spell.
static COPY: CardDef = vellum_card::card(
    "Test Repeat Copy",
    &[Face {
        types: Types::INSTANT,
        abilities: &[Ability::spell()
            .target(&TargetSpec::spell())
            .effect(&Effect::CopySpell {
                spells: TARGET,
                count: Amount::Fixed(1),
                except: None,
                new_targets: false,
            })],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

const ENTWINED_MODES: &[Mode] = &[
    Mode::new(&draw(you(), 1), &[]),
    Mode::new(&gain(Amount::Count(&hand_of(&Players::You))), &[]),
];

/// {1} Instant: Choose one — Draw a card; or you gain 1 life for each card in your hand.
/// Entwine {2}.
static ENTWINE: CardDef = vellum_card::card(
    "Test Entwine",
    &[Face {
        cost: mana("{1}"),
        types: Types::INSTANT,
        casting: &[CastingOption::Entwine {
            cost: mana("{2}"),
            parts: &[],
        }],
        abilities: &[Ability::modal(&Modal {
            tiered: false,
            choose: 1,
            repeat: false,
            modes: ENTWINED_MODES,
            extra: None,
            spree: false,
        })],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

const TARGETED_MODES: &[Mode] = &[
    Mode::new(&gain(Amount::Fixed(2)), &[]),
    Mode::new(&Effect::ReturnToHand(TARGET), &[TargetSpec::creature()]),
];

/// {1} Instant: Choose one — You gain 2 life; or return target creature to its owner's hand.
/// Entwine {1}.
static TARGETED_ENTWINE: CardDef = vellum_card::card(
    "Test Targeted Entwine",
    &[Face {
        cost: mana("{1}"),
        types: Types::INSTANT,
        casting: &[CastingOption::Entwine {
            cost: mana("{1}"),
            parts: &[],
        }],
        abilities: &[Ability::modal(&Modal {
            tiered: false,
            choose: 1,
            repeat: false,
            modes: TARGETED_MODES,
            extra: None,
            spree: false,
        })],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

const SPREE_MODES: &[Mode] = &[
    Mode::new(&gain(Amount::Fixed(1)), &[]).costed(mana("{1}"), None),
    Mode::new(&draw(you(), 1), &[]).costed(mana("{2}"), None),
    Mode::new(&Effect::ReturnToHand(TARGET), &[TargetSpec::creature()]).costed(mana("{3}"), None),
];
const SPREE_MODAL: Modal = Modal::spree(SPREE_MODES);

/// {1} Instant: Spree. + {1} — You gain 1 life. + {2} — Draw a card. + {3} — Return target
/// creature to its owner's hand (as Three Steps Ahead).
static SPREE: CardDef = vellum_card::card(
    "Test Spree",
    &[Face {
        cost: mana("{1}"),
        types: Types::INSTANT,
        abilities: &[Ability::modal(&SPREE_MODAL)],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

const TWO_TARGET_MODES: &[Mode] = &[
    Mode::new(&Effect::ReturnToHand(TARGET), &[TargetSpec::creature()]).costed(mana("{1}"), None),
    Mode::new(&Effect::PutIntoGraveyard(TARGET), &[TargetSpec::creature()])
        .costed(mana("{1}"), None),
];
const TWO_TARGET_MODAL: Modal = Modal::spree(TWO_TARGET_MODES);

/// {0} Instant: Spree. + {1} — Return target creature to its owner's hand. + {1} — Put target
/// creature into its owner's graveyard.
static TARGETED_SPREE: CardDef = vellum_card::card(
    "Test Targeted Spree",
    &[Face {
        types: Types::INSTANT,
        abilities: &[Ability::modal(&TWO_TARGET_MODAL)],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

/// {0} Instant: Return target creature to its owner's hand.
static BOUNCE: CardDef = vellum_card::card(
    "Test Repeat Bounce",
    &[Face {
        types: Types::INSTANT,
        abilities: &[Ability::spell()
            .target(&TargetSpec::creature())
            .effect(&Effect::ReturnToHand(TARGET))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

static BEAR: CardDef = vellum_card::card(
    "Test Repeat Bear",
    &[Face {
        cost: mana("{2}"),
        types: Types::CREATURE,
        power: Some(2),
        toughness: Some(2),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

static CARDS: CardTable = CardTable::new(&[
    &ISLAND,
    &CHALICE,
    &GROWTH,
    &COPY,
    &ENTWINE,
    &TARGETED_ENTWINE,
    &SPREE,
    &TARGETED_SPREE,
    &BOUNCE,
    &BEAR,
]);

const DECK: &Decklist = &[
    (20, "Test Island"),
    (2, CHALICE.name),
    (2, GROWTH.name),
    (2, COPY.name),
    (2, ENTWINE.name),
    (2, TARGETED_ENTWINE.name),
    (2, SPREE.name),
    (2, TARGETED_SPREE.name),
    (2, BOUNCE.name),
    (3, BEAR.name),
];

fn game(mana: u8) -> Game {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    if mana > 0 {
        let _ =
            g.s.add_mana(g.me, None, ManaColor::Colorless, mana)
                .unwrap();
    }
    g
}

fn numbers(d: &Decision, purpose: Purpose) -> Vec<u8> {
    assert_eq!(
        (d.kind, d.prompt.purpose),
        (DecisionKind::Mode, purpose),
        "{d:?}"
    );
    d.candidates
        .options()
        .map(|opt| match opt {
            Opt::Number(n) => n,
            other => panic!("not a number: {other:?}"),
        })
        .collect()
}

fn options(d: &Decision) -> Vec<Opt> {
    d.candidates.options().collect()
}

fn hand_size(g: &Game) -> usize {
    g.s.zone(ZoneKey::Of(g.me, Zone::Hand)).count() as usize
}

fn life(g: &Game) -> i64 {
    g.s.player(g.me).life().into()
}

fn pool(g: &Game) -> u64 {
    g.s.player(g.me).mana()[ManaColor::Colorless].into()
}

/// Lets the stack resolve, both players passing, and stops at the first priority after it is
/// empty, before the game moves on to the next step.
fn resolve(g: &mut Game) {
    while !g.s.stack().is_empty() {
        let d = g.current();
        assert_eq!(d.kind, DecisionKind::Priority, "{d:?}");
        let pass = super::cast::index_of(&d, Opt::Pass).expect("a pass");
        g.choose(pass);
    }
}

fn entwined(slot: crate::facade::Slot) -> Opt {
    Opt::Cast {
        slot,
        face: FaceIx::FRONT,
        costs: Castings::NONE.with(0),
    }
}

#[test]
fn multikicker_counts_each_payment_on_the_permanent() {
    for (kicks, mana) in [(0u8, 1), (1, 3), (2, 5)] {
        let mut g = game(mana);
        let chalice = g.give(g.me, CHALICE.name, Zone::Hand);
        g.pick(cast(chalice));
        if mana > 1 {
            let most = (mana - 1) / 2;
            let offered = numbers(&g.decide(), Purpose::Multikicker);
            assert_eq!(offered, (0..=most).collect::<Vec<_>>());
            g.pick(Opt::Number(kicks));
        }
        assert_eq!(pool(&g), 0);
        resolve(&mut g);
        assert_eq!(g.s.object(chalice).zone(), Zone::Battlefield);
        assert_eq!(g.s.counters_of(chalice, CounterKind::Charge), kicks);
        assert_eq!(g.s.times_kicked(chalice), kicks);
        // Kicked once or more, it is kicked; a permanent with no kick remembers nothing.
        assert_eq!(g.s.paid(chalice, CastingKind::Kicker), kicks > 0);
    }
}

#[test]
fn multikicker_counts_on_the_spell_and_one_kick_is_kicked() {
    for kicks in 0u8..=2 {
        let mut g = game(3);
        let growth = g.give(g.me, GROWTH.name, Zone::Hand);
        let (hand, before) = (hand_size(&g), life(&g));
        g.pick(cast(growth));
        assert_eq!(numbers(&g.decide(), Purpose::Multikicker), vec![0, 1, 2]);
        g.pick(Opt::Number(kicks));
        assert_eq!(pool(&g), u64::from(2 - kicks));
        resolve(&mut g);
        assert_eq!(life(&g), before + i64::from(kicks));
        let drew = usize::from(kicks > 0);
        assert_eq!(hand_size(&g), hand - 1 + drew, "kicked {kicks} times");
    }
}

#[test]
fn a_copy_of_a_multikicked_spell_keeps_the_count() {
    let mut g = game(3);
    let growth = g.give(g.me, GROWTH.name, Zone::Hand);
    let copy = g.give(g.me, COPY.name, Zone::Hand);
    let (hand, before) = (hand_size(&g), life(&g));
    g.pick(cast(growth));
    g.pick(Opt::Number(2));
    assert_eq!(g.decide().player, g.me);
    g.pick(cast(copy));
    resolve(&mut g);
    // The copy and the spell each gain 2 life and draw a card.
    assert_eq!(life(&g), before + 4);
    assert_eq!(hand_size(&g), hand - 2 + 2);
}

#[test]
fn an_entwined_spell_follows_both_modes_in_printed_order() {
    // Without entwine, one mode is chosen.
    let mut g = game(3);
    let spell = g.give(g.me, ENTWINE.name, Zone::Hand);
    let (hand, before) = (hand_size(&g), life(&g));
    g.pick(cast(spell));
    let d = g.decide();
    assert_eq!(d.prompt.purpose, Purpose::Modes);
    assert_eq!(options(&d), vec![Opt::Number(0), Opt::Number(1)]);
    g.pick(Opt::Number(0));
    assert_eq!(pool(&g), 2);
    resolve(&mut g);
    assert_eq!(hand_size(&g), hand);
    assert_eq!(life(&g), before);

    // Entwined, it asks no mode, draws first and then counts the card it drew.
    let mut g = game(3);
    let spell = g.give(g.me, ENTWINE.name, Zone::Hand);
    let (hand, before) = (hand_size(&g), life(&g));
    g.pick(entwined(spell));
    assert_eq!(pool(&g), 0);
    resolve(&mut g);
    assert_eq!(hand_size(&g), hand);
    assert_eq!(life(&g), before + hand as i64);
}

#[test]
fn entwine_is_offered_only_when_every_mode_is_legal_and_affordable() {
    let mut g = game(2);
    let spell = g.give(g.me, TARGETED_ENTWINE.name, Zone::Hand);
    // No creature to target: the spell can be cast for its first mode only.
    let d = g.decide();
    assert!(super::cast::index_of(&d, cast(spell)).is_some());
    assert!(super::cast::index_of(&d, entwined(spell)).is_none());

    let bear = g.give(g.them, BEAR.name, Zone::Battlefield);
    assert!(super::cast::index_of(&g.decide(), entwined(spell)).is_some());
    let before = life(&g);
    // Both modes are chosen without asking, and the one creature is the forced target.
    g.pick(entwined(spell));
    assert_eq!(pool(&g), 0);
    resolve(&mut g);
    assert_eq!(life(&g), before + 2);
    assert_eq!(g.s.object(bear).zone(), Zone::Hand);

    // With one mana, entwine {1} cannot be paid on top of the spell's {1}.
    let mut g = game(1);
    let spell = g.give(g.me, TARGETED_ENTWINE.name, Zone::Hand);
    g.give(g.them, BEAR.name, Zone::Battlefield);
    assert!(super::cast::index_of(&g.decide(), entwined(spell)).is_none());
}

#[test]
fn a_spree_spell_offers_done_first_once_it_has_a_mode() {
    // {1} + {1} affords only the first mode, and the third has no target: the one mode is
    // chosen without asking.
    let mut g = game(2);
    let spell = g.give(g.me, SPREE.name, Zone::Hand);
    let before = life(&g);
    g.pick(cast(spell));
    assert_eq!(pool(&g), 0);
    resolve(&mut g);
    assert_eq!(life(&g), before + 1);

    let mut g = game(5);
    let spell = g.give(g.me, SPREE.name, Zone::Hand);
    g.give(g.them, BEAR.name, Zone::Battlefield);
    g.pick(cast(spell));
    let d = g.decide();
    assert_eq!(d.prompt.purpose, Purpose::Modes);
    assert_eq!(
        options(&d),
        vec![Opt::Number(0), Opt::Number(1), Opt::Number(2)]
    );
    g.pick(Opt::Number(1));
    // Done comes first, then the modes still affordable: {1} + {2} leaves {2}, not {3}.
    assert_eq!(options(&g.decide()), vec![Opt::Pass, Opt::Number(0)]);
    g.choose(Choice(0));
    assert_eq!(pool(&g), 2);
    resolve(&mut g);
}

#[test]
fn a_spree_spell_with_every_mode_pays_every_cost() {
    let mut g = game(7);
    let spell = g.give(g.me, SPREE.name, Zone::Hand);
    let bear = g.give(g.them, BEAR.name, Zone::Battlefield);
    let (hand, before) = (hand_size(&g), life(&g));
    g.pick(cast(spell));
    g.pick(Opt::Number(2));
    g.pick(Opt::Number(0));
    g.pick(Opt::Number(1));
    // The one creature is the forced target, and {1} + {1} + {2} + {3} is paid.
    assert_eq!(pool(&g), 0);
    resolve(&mut g);
    assert_eq!(life(&g), before + 1);
    assert_eq!(hand_size(&g), hand);
    assert_eq!(g.s.object(bear).zone(), Zone::Hand);
}

#[test]
fn a_spree_mode_whose_target_left_is_skipped_while_the_others_resolve() {
    let mut g = game(2);
    let spell = g.give(g.me, TARGETED_SPREE.name, Zone::Hand);
    let bounce = g.give(g.them, BOUNCE.name, Zone::Hand);
    let first = g.give(g.them, BEAR.name, Zone::Battlefield);
    let second = g.give(g.them, BEAR.name, Zone::Battlefield);
    g.pick(cast(spell));
    g.pick(Opt::Number(0));
    g.pick(Opt::Number(1));
    // The two bears are interchangeable, so the first mode's target is chosen without asking
    // and the second mode takes the other.
    let other = |slot| if slot == first { second } else { first };
    let returned = g.s.stack().last().unwrap().targets.as_slice()[0]
        .as_object()
        .unwrap()
        .slot;
    g.pick_object(other(returned));
    // The opponent returns the first mode's target in response.
    while g.decide().player != g.them {
        g.pick(Opt::Pass);
    }
    g.pick(cast(bounce));
    g.pick_object(returned);
    resolve(&mut g);
    assert_eq!(g.s.object(returned).zone(), Zone::Hand);
    assert_eq!(g.s.object(other(returned)).zone(), Zone::Graveyard);
    assert_eq!(g.s.object(spell).zone(), Zone::Graveyard);
}

#[test]
fn the_repeated_costs_render_as_oracle_text() {
    use vellum_card::render::render;
    assert_eq!(
        render(&CHALICE),
        "Multikicker {2}\nThis artifact enters with a charge counter on it for each time it \
         was kicked."
    );
    assert_eq!(
        render(&SPREE),
        "Spree\n+ {1} — You gain 1 life.\n+ {2} — Draw a card.\n+ {3} — Return target \
         creature to its owner's hand."
    );
    assert!(
        render(&ENTWINE).ends_with("Entwine {2}"),
        "{}",
        render(&ENTWINE)
    );
}
