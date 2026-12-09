//! Replicate ([CR 702.56a]) and `TargetKind::SpellOrTriggeredAbility`: paying replicate 0
//! times (no trigger), paying replicate 2 times with retargeting onto distinct targets,
//! countering the original spell while the replicate trigger still resolves and copies it
//! (`Capability::ReadsDepartedSpell`), and targeting a colored permanent's triggered ability
//! or a colorless spell while rejecting colored spells.
//!
//! [CR 702.56a]: https://yawgatog.com/resources/magic-rules/#R70256a

use vellum_card::effect::build::{
    counter, deal_damage_to_any_target, draw, gain_life, target, you,
};
use vellum_card::{CastingOption, Colors, ManaCost, TargetKind, TargetSpec, Trigger, mana};

use super::cast::{Game, ISLAND, cast};
use crate::facade::card::{
    Ability, CardDef, Face, ManaColor, ManaSet, Purpose, Subtype, Subtypes, Supertypes, Types,
};
use crate::facade::filter::Filter;
use crate::facade::state::Zone;
use crate::facade::{CardTable, Choice, Decision, DecisionKind, Decklist, Opt, Profile};

static MOUNTAIN: CardDef = CardDef {
    name: "Test Mountain",
    shape: vellum_card::definition::Shape::Single,
    tokens: &[],
    faces: &[Face {
        supertypes: Supertypes::BASIC,
        types: Types::LAND,
        subtypes: crate::facade::card::SubtypeWords::new(Subtypes::of(&[Subtype::Mountain])),
        abilities: &[Ability::tap_for_mana(ManaSet::one(ManaColor::Red))],
        ..Face::EMPTY
    }],
};

static FOREST: CardDef = CardDef {
    name: "Test Forest",
    shape: vellum_card::definition::Shape::Single,
    tokens: &[],
    faces: &[Face {
        supertypes: Supertypes::BASIC,
        types: Types::LAND,
        subtypes: crate::facade::card::SubtypeWords::new(Subtypes::of(&[Subtype::Forest])),
        abilities: &[Ability::tap_for_mana(ManaSet::one(ManaColor::Green))],
        ..Face::EMPTY
    }],
};

static COUNTER: CardDef = CardDef {
    name: "Test Counter",
    shape: vellum_card::definition::Shape::Single,
    tokens: &[],
    faces: &[Face {
        cost: mana("{U}"),
        types: Types::INSTANT,
        abilities: &[Ability::spell()
            .targeting(&[TargetSpec::spell()])
            .effect(&counter(target()))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
};

/// {R} Instant: Replicate {1}. Deals 1 damage to any target.
static PING: CardDef = CardDef {
    name: "Test Replicate Ping",
    shape: vellum_card::definition::Shape::Single,
    tokens: &[],
    faces: &[Face {
        cost: mana("{R}"),
        types: Types::INSTANT,
        casting: &[CastingOption::Replicate(ManaCost::generic(1))],
        abilities: &[
            Ability::replicate(),
            Ability::spell()
                .targeting(&[TargetSpec::any_target()])
                .effect(&deal_damage_to_any_target(1)),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
};

/// {U} Instant: Replicate {1}. Counter target triggered ability or colorless spell.
static CONSIGN: CardDef = CardDef {
    name: "Test Consign",
    shape: vellum_card::definition::Shape::Single,
    tokens: &[],
    faces: &[Face {
        cost: mana("{U}"),
        types: Types::INSTANT,
        casting: &[CastingOption::Replicate(ManaCost::generic(1))],
        abilities: &[
            Ability::replicate(),
            Ability::spell()
                .targeting(&[TargetSpec::one(
                    TargetKind::SpellOrTriggeredAbility,
                    Filter::Colorless,
                )])
                .effect(&counter(target())),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
};

/// {G} 1/1 green creature with an ETB trigger: "When this creature enters, draw a card."
static ELF: CardDef = CardDef {
    name: "Test Etb Elf",
    shape: vellum_card::definition::Shape::Single,
    tokens: &[],
    faces: &[Face {
        cost: mana("{G}"),
        colors: Colors::GREEN,
        types: Types::CREATURE,
        power: Some(1),
        toughness: Some(1),
        abilities: &[Ability::triggered(&Trigger::ENTERS).effect(&draw(you(), 1))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
};

/// {1} Colorless artifact spell (no abilities).
static RELIC: CardDef = CardDef {
    name: "Test Relic",
    shape: vellum_card::definition::Shape::Single,
    tokens: &[],
    faces: &[Face {
        cost: mana("{1}"),
        types: Types::ARTIFACT,
        has_mana_cost: true,
        ..Face::EMPTY
    }],
};

/// {1} 1/1 colorless artifact creature.
static CONSTRUCT: CardDef = CardDef {
    name: "Test Construct",
    shape: vellum_card::definition::Shape::Single,
    tokens: &[],
    faces: &[Face {
        cost: mana("{1}"),
        types: Types::ARTIFACT.union(Types::CREATURE),
        power: Some(1),
        toughness: Some(1),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
};

static RED_REPLICATE: CardDef = vellum_card::card(
    "Test Red Replicate",
    &[Face {
        cost: mana("{R}"),
        types: Types::INSTANT,
        casting: &[CastingOption::Replicate(mana("{R}"))],
        abilities: &[
            Ability::replicate(),
            Ability::spell().effect(&gain_life(you(), 1)),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

static HYBRID_REPLICATE: CardDef = vellum_card::card(
    "Test Hybrid Replicate",
    &[Face {
        cost: mana("{R/G}"),
        types: Types::INSTANT,
        casting: &[CastingOption::Replicate(mana("{R/G}"))],
        abilities: &[
            Ability::replicate(),
            Ability::spell().effect(&gain_life(you(), 1)),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

static CARDS: CardTable = CardTable::new(&[
    &ISLAND,
    &MOUNTAIN,
    &FOREST,
    &COUNTER,
    &PING,
    &CONSIGN,
    &ELF,
    &RELIC,
    &CONSTRUCT,
    &RED_REPLICATE,
    &HYBRID_REPLICATE,
]);

const DECK: &Decklist = &[
    (5, "Test Island"),
    (5, "Test Mountain"),
    (5, "Test Forest"),
    (2, "Test Counter"),
    (2, "Test Replicate Ping"),
    (2, "Test Consign"),
    (2, "Test Etb Elf"),
    (2, "Test Relic"),
    (2, "Test Construct"),
    (1, RED_REPLICATE.name),
    (1, HYBRID_REPLICATE.name),
];

fn offered_numbers(d: &Decision) -> Vec<u8> {
    assert_eq!(
        (d.kind, d.prompt.purpose),
        (DecisionKind::Mode, Purpose::Replicate),
        "{d:?}"
    );
    (0..d.len())
        .filter_map(|i| match d.candidates.option(Choice(i as u16)) {
            Some(Opt::Number(n)) => Some(n),
            _ => None,
        })
        .collect()
}

fn tapped_count(g: &Game) -> usize {
    g.s.battlefield()
        .iter()
        .filter(|&&slot| g.s.object(slot).is_tapped())
        .count()
}

fn pass_both(g: &mut Game) {
    g.pick(Opt::Pass);
    g.pick(Opt::Pass);
}

#[test]
fn replicate_zero_skips_trigger_and_unaffordable_skips_prompt() {
    // With only 1 Mountain, replicate {1} cannot be paid: no Replicate prompt is asked.
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    g.give(g.me, "Test Mountain", Zone::Battlefield);
    let ping = g.give(g.me, "Test Replicate Ping", Zone::Hand);

    g.pick(cast(ping));
    let d = g.decide();
    assert_eq!(d.kind, DecisionKind::Target);
    g.pick(Opt::Player(g.them));
    // Only the spell is on the stack, no replicate trigger.
    assert_eq!(g.s.stack().len(), 1);
    pass_both(&mut g);
    assert_eq!(g.s.player(g.them).life(), 19);

    // With 3 Mountains, replicate offers 0, 1, 2; choosing 0 taps only 1 Mountain and does not
    // enqueue the replicate cast trigger.
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    for _ in 0..3 {
        g.give(g.me, "Test Mountain", Zone::Battlefield);
    }
    let ping = g.give(g.me, "Test Replicate Ping", Zone::Hand);

    g.pick(cast(ping));
    assert_eq!(offered_numbers(&g.decide()), vec![0, 1, 2]);
    g.pick(Opt::Number(0));
    assert_eq!(g.decide().kind, DecisionKind::Target);
    g.pick(Opt::Player(g.them));
    assert_eq!(g.s.stack().len(), 1);
    assert_eq!(tapped_count(&g), 1);
    pass_both(&mut g);
    assert_eq!(g.s.player(g.them).life(), 19);
}

#[test]
fn replicate_two_creates_two_copies_with_retargeting() {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    for _ in 0..3 {
        g.give(g.me, "Test Mountain", Zone::Battlefield);
    }
    let construct = g.give(g.them, "Test Construct", Zone::Battlefield);
    let ping = g.give(g.me, "Test Replicate Ping", Zone::Hand);

    g.pick(cast(ping));
    assert_eq!(offered_numbers(&g.decide()), vec![0, 1, 2]);
    g.pick(Opt::Number(2));

    // Original spell targets opponent.
    assert_eq!(g.decide().kind, DecisionKind::Target);
    g.pick(Opt::Player(g.them));

    // All 3 Mountains tapped ({R} + 2 * {1}). Neither player has an instant-speed play, so
    // the replicate trigger resolves automatically and asks to retarget each of the 2 copies.
    assert_eq!(tapped_count(&g), 3);

    // Retarget first copy to the opponent's 1/1 Construct, keep second copy targeting the
    // opponent.
    let d = g.decide();
    assert_eq!(d.prompt.purpose, Purpose::Retarget);
    g.pick(Opt::Object(construct));

    let d = g.decide();
    assert_eq!(d.prompt.purpose, Purpose::Retarget);
    // Option 0 keeps the original target (opponent).
    g.choose(Choice(0));

    // Advance past resolution of the 2 copies + original spell.
    let _ = g.decide();
    assert_eq!(g.s.object(construct).zone(), Zone::Graveyard);
    assert_eq!(g.s.player(g.them).life(), 18);
}

#[test]
fn replicate_trigger_copies_countered_original_spell() {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    for _ in 0..3 {
        g.give(g.me, "Test Mountain", Zone::Battlefield);
    }
    g.give(g.them, "Test Island", Zone::Battlefield);
    let ping = g.give(g.me, "Test Replicate Ping", Zone::Hand);
    let counterspell = g.give(g.them, "Test Counter", Zone::Hand);

    g.pick(cast(ping));
    g.pick(Opt::Number(2));
    g.pick(Opt::Player(g.them));
    assert_eq!(g.s.stack().len(), 2);

    // P0 auto-passes; P1 gets priority and counters the original spell (the sole spell on the
    // stack, so targeting is forced) while the Replicate trigger is on top.
    assert_eq!(g.decide().player, g.them);
    g.pick(cast(counterspell));

    // Counterspell resolves (original Ping goes to graveyard), then the Replicate trigger
    // still resolves and copies the departed spell twice!
    assert_eq!(g.decide().prompt.purpose, Purpose::Retarget);
    assert_eq!(g.s.object(ping).zone(), Zone::Graveyard);
    g.choose(Choice(0));
    assert_eq!(g.decide().prompt.purpose, Purpose::Retarget);
    g.choose(Choice(0));

    // Advance past resolution of both copies: 2 damage to opponent.
    let _ = g.decide();
    assert_eq!(g.s.player(g.them).life(), 18);
}

#[test]
fn an_unaffordable_hybrid_replicate_keeps_the_small_game() {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    let spell = g.give(g.me, HYBRID_REPLICATE.name, Zone::Hand);
    let _ = g.s.add_mana(g.me, None, ManaColor::Red, 7).unwrap();
    g.pick(cast(spell));
    assert_eq!(offered_numbers(&g.decide()), (0..=6).collect::<Vec<_>>());
}

#[test]
fn large_replicate_pays_for_the_original_and_every_copy() {
    for (spell, red, green, most, chosen) in [
        (&RED_REPLICATE, 255, 0, 254, 254),
        (&RED_REPLICATE, 256, 0, 255, 255),
        (&RED_REPLICATE, 257, 0, 256, 255),
        (&RED_REPLICATE, 257, 0, 256, 256),
        (&HYBRID_REPLICATE, 128, 129, 256, 256),
    ] {
        use crate::facade::{Replay, Scratch, Step, apply, next};

        let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
        g.give(g.me, spell.name, Zone::Hand);
        let mut state = g.s.widen();
        for (color, amount) in [(ManaColor::Red, red), (ManaColor::Green, green)] {
            if amount != 0 {
                let _ = state.add_mana(g.me, None, color, amount).unwrap();
            }
        }
        let mut scratch = Scratch::new();
        let Step::Decide(d) = next(&mut state, &g.t, &mut scratch, &mut Replay) else {
            panic!("expected priority with {spell:?} in hand");
        };
        let cast = d
            .candidates
            .options()
            .position(|opt| matches!(opt, Opt::Cast { .. }))
            .unwrap();
        apply(
            &mut state,
            &g.t,
            &mut scratch,
            &mut Replay,
            Choice(cast as u16),
        );

        let Step::Decide(d) = next(&mut state, &g.t, &mut scratch, &mut Replay) else {
            panic!("expected a replicate decision");
        };
        assert_eq!(
            (d.kind, d.prompt.purpose),
            (DecisionKind::Mode, Purpose::Replicate)
        );
        assert_eq!(
            d.candidates.options().collect::<Vec<_>>(),
            (0..=most).map(Opt::Number).collect::<Vec<_>>(),
        );
        if red == 255 {
            assert!(matches!(
                state.try_relayout::<vellum_kernel::Small>(&g.t),
                Err(vellum_kernel::Misfit::ListTooLong {
                    list: "replicate options",
                    ..
                })
            ));
        }
        apply(&mut state, &g.t, &mut scratch, &mut Replay, Choice(chosen));
        let mana = state.player(g.me).mana();
        assert_eq!(
            mana[ManaColor::Red] + mana[ManaColor::Green],
            red + green - u64::from(chosen) - 1
        );

        let _ = next(&mut state, &g.t, &mut scratch, &mut Replay);
        assert_eq!(state.player(g.me).life(), 20 + i64::from(chosen) + 1);
    }
}

#[test]
fn spell_or_triggered_ability_targets_colored_trigger_and_colorless_spell_only() {
    // 1. Renders Oracle text cleanly.
    assert_eq!(
        vellum_card::render::render(&CONSIGN),
        "Replicate {1}\nCounter target triggered ability or colorless spell."
    );

    // 2. Rejects a colored spell on the stack, then targets that colored creature's ETB
    //    triggered ability once it enters.
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    g.give(g.me, "Test Forest", Zone::Battlefield);
    g.give(g.them, "Test Island", Zone::Battlefield);
    let elf = g.give(g.me, "Test Etb Elf", Zone::Hand);
    let consign = g.give(g.them, "Test Consign", Zone::Hand);
    let counterspell = g.give(g.them, "Test Counter", Zone::Hand);
    let hand_before =
        g.s.zone(crate::facade::state::ZoneKey::Of(g.me, Zone::Hand))
            .count();

    g.pick(cast(elf));
    // P1 gets priority (because Counter can target the green spell), but Consign cannot be cast
    // targeting a colored spell!
    assert_eq!(g.decide().player, g.them);
    assert!(g.offers_cast(counterspell));
    assert!(
        !g.offers_cast(consign),
        "Consign must not be castable targeting a colored spell"
    );
    // Let the green creature resolve so its ETB triggered ability goes on the stack.
    g.pick(Opt::Pass);
    assert_eq!(g.decide().player, g.them);
    assert_eq!(g.s.object(elf).zone(), Zone::Battlefield);
    assert_eq!(g.s.stack().len(), 1);

    // P1 casts Consign targeting the green permanent's triggered ability (the sole legal
    // target on the stack, so targeting is forced) and counters it.
    g.pick(cast(consign));
    let _ = g.decide();
    assert_eq!(g.s.stack().len(), 0);
    assert_eq!(
        g.s.zone(crate::facade::state::ZoneKey::Of(g.me, Zone::Hand))
            .count(),
        hand_before - 1
    );

    // 3. Can target a colorless spell on the stack and counter it.
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    g.give(g.me, "Test Forest", Zone::Battlefield);
    g.give(g.them, "Test Island", Zone::Battlefield);
    let relic = g.give(g.me, "Test Relic", Zone::Hand);
    let consign = g.give(g.them, "Test Consign", Zone::Hand);

    g.pick(cast(relic));
    assert_eq!(g.decide().player, g.them);
    g.pick(cast(consign));
    let _ = g.decide();
    assert_eq!(g.s.object(relic).zone(), Zone::Graveyard);
}
