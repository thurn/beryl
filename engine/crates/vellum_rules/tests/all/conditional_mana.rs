//! Amounts that read the game and mana abilities with a condition: devotion, a mana ability
//! that makes other mana under a condition ("If a card is exiled with this land, add {C}{C}
//! instead"), and one that may be activated only while a condition holds ("Activate only if
//! you control three or more artifacts"). The mana solver and the reference payer, which plays
//! every sequence of mana abilities, must agree on each.

use super::cast::{Game, TREASURE, cast, index_of};
use crate::facade::bitboard::Bitboard;
use crate::facade::ids::Slot;
use crate::facade::mana::{self, Paying};
use crate::facade::replacement::event::Sink;
use crate::facade::{CardTable, Opt, Profile, reference};
use vellum_card::definition::Shape;
use vellum_card::effect::build::{
    add_mana_of_one_color, exile_linked, gain_life, hand_of, if_then, permanents_controlled_by,
    sequence, you,
};
use vellum_card::phrases::when_enters;
use vellum_card::{
    Ability, AbilityIx, Amount, CardDef, Colors, Comparison, Condition, Cost, CounterKind, Effect,
    Face, Filter, Kinds, ManaColor, ManaCost, ManaSet, ObjectAbility, Objects, Players, Purpose,
    Term, Types, Zone,
};

/// "You gain life equal to your devotion to white."
static PRAYER: CardDef = CardDef {
    name: "Test Devotion Prayer",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::SORCERY,
        abilities: &[Ability::spell().effect(&Effect::GainLife {
            player: you(),
            amount: Amount::Devotion {
                players: Players::You,
                colors: Colors::WHITE,
            },
        })],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// An enchantment costing {1}{W}{W}{B}: two white symbols.
static SHRINE: CardDef = CardDef {
    name: "Test White Shrine",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::ENCHANTMENT,
        cost: vellum_card::mana("{1}{W}{W}{B}"),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// An enchantment costing {W/B}{W/B}{U/R}: two symbols that are white, among others.
static HYBRID: CardDef = CardDef {
    name: "Test Hybrid Shrine",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::ENCHANTMENT,
        cost: vellum_card::mana("{W/B}{W/B}{U/R}"),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static LUCKY: Condition = Condition::Compare(
    Amount::Counters(Objects::This, CounterKind::Luck),
    Comparison::AtLeast,
    Amount::Fixed(1),
);

/// "{T}: Add {C}. If this land has a luck counter on it, instead add one mana of any color."
static CAVE: CardDef = CardDef {
    name: "Test Lucky Cave",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::LAND,
        abilities: &[Ability::mana_of(
            Cost::TAP,
            &[
                Term {
                    kinds: Kinds::Fixed(1 << 5),
                    amount: Amount::If {
                        condition: &LUCKY,
                        then: &Amount::Fixed(0),
                        otherwise: &Amount::Fixed(1),
                    },
                    uniform: false,
                },
                Term {
                    kinds: Kinds::Fixed(0b1_1111),
                    amount: Amount::If {
                        condition: &LUCKY,
                        then: &Amount::Fixed(1),
                        otherwise: &Amount::Fixed(0),
                    },
                    uniform: true,
                },
            ],
        )],
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// "When this land enters, exile a card from your hand. {T}: Add {C}. If a card is exiled
/// with this land, add {C}{C} instead."
static LABYRINTH: CardDef = CardDef {
    name: "Test Exile Labyrinth",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::ARTIFACT,
        abilities: &[
            when_enters(&exile_linked(hand_of(&you()))),
            Ability::mana_of(
                Cost::TAP,
                &[Term::counted(
                    ManaColor::Colorless,
                    Amount::If {
                        condition: &Condition::Compare(
                            Amount::Count(&Objects::ExiledWithThis),
                            Comparison::AtLeast,
                            Amount::Fixed(1),
                        ),
                        then: &Amount::Fixed(2),
                        otherwise: &Amount::Fixed(1),
                    },
                )],
            ),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// "{T}: Add one mana of any color. Activate only if you control three or more artifacts."
static MOX: CardDef = CardDef {
    name: "Test Metal Mox",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::ARTIFACT,
        abilities: &[
            Ability::mana(Cost::TAP, ManaSet::any_color(1)).only_if(&Condition::Compare(
                Amount::Count(&Objects::All {
                    zone: Zone::Battlefield,
                    filter: Filter::All(&[
                        Filter::Types(Types::ARTIFACT),
                        Filter::Whose(&Players::You),
                    ]),
                }),
                Comparison::AtLeast,
                Amount::Fixed(3),
            )),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// An artifact with no ability.
static TRINKET: CardDef = CardDef {
    name: "Test Trinket",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::ARTIFACT,
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static CARDS: CardTable = CardTable::new(&[
    &PRAYER, &SHRINE, &HYBRID, &CAVE, &LABYRINTH, &MOX, &TRINKET, &TREASURE,
]);

fn game() -> Game {
    let deck = &[
        (4, PRAYER.name),
        (4, SHRINE.name),
        (4, HYBRID.name),
        (4, CAVE.name),
        (4, LABYRINTH.name),
        (4, MOX.name),
        (12, TRINKET.name),
        (4, TREASURE.name),
    ];
    Game::with(&CARDS, deck, Profile::EXACT)
}

/// A cost of one symbol of each of `colors`.
fn symbols(colors: &[ManaColor]) -> ManaCost {
    let mut symbols = [0; 6];
    for color in colors {
        symbols[color.index()] += 1;
    }
    ManaCost::new(0, symbols)
}

/// Whether the solver finds a plan for `cost`, having checked that the reference payer, which
/// plays every sequence of mana abilities, agrees.
fn payable(g: &mut Game, cost: ManaCost) -> bool {
    // The layers' results, after the test changed the board.
    g.current();
    reference::check_references(&g.s, &g.t).unwrap();
    let plans = mana::plans(
        &g.s,
        &g.t,
        &mut Sink::off(),
        g.me,
        cost,
        Bitboard::EMPTY,
        false,
        Paying::NOTHING,
    )
    .unwrap();
    let found = !plans.is_empty();
    assert_eq!(
        reference::reference_sequences(&g.s, &g.t, g.me, cost),
        Some(found),
        "{cost:?}"
    );
    found
}

/// Pays `cost` with the solver's plan, which must leave the pool empty, and returns the state
/// after.
fn pay(g: &mut Game, cost: ManaCost) -> crate::facade::state::State {
    g.current();
    let plans = mana::plans(
        &g.s,
        &g.t,
        &mut Sink::off(),
        g.me,
        cost,
        Bitboard::EMPTY,
        false,
        Paying::NOTHING,
    )
    .unwrap();
    let mut paid = g.s;
    mana::pay(
        &mut paid,
        &g.t,
        &mut Sink::off(),
        g.me,
        cost,
        Bitboard::EMPTY,
        plans.only().unwrap(),
        Paying::NOTHING,
    )
    .unwrap();
    assert_eq!(paid.player(g.me).mana().amounts(), [0; 6]);
    paid
}

/// Whether the open decision offers `opt`.
fn offers(g: &mut Game, opt: Opt) -> bool {
    let d = g.current();
    index_of(&d, opt).is_some()
}

#[test]
fn devotion_counts_the_symbols_of_its_color_among_the_players_permanents() {
    let mut g = game();
    // Two white symbols, and a hybrid symbol for each of its colors: two more.
    g.give(g.me, SHRINE.name, Zone::Battlefield);
    g.give(g.me, HYBRID.name, Zone::Battlefield);
    // Neither a card in hand nor an opponent's permanent counts.
    g.give(g.me, SHRINE.name, Zone::Hand);
    g.give(g.them, SHRINE.name, Zone::Battlefield);
    let prayer = g.give(g.me, PRAYER.name, Zone::Hand);
    let life = g.s.player(g.me).life();
    g.pick(cast(prayer));
    g.pass_both();
    assert_eq!(g.s.player(g.me).life(), life + 4);
}

#[test]
fn a_counter_changes_the_kind_a_mana_ability_makes() {
    let mut g = game();
    let cave = g.give(g.me, CAVE.name, Zone::Battlefield);
    assert!(payable(&mut g, symbols(&[ManaColor::Colorless])));
    assert!(!payable(&mut g, symbols(&[ManaColor::Green])));

    g.s.board()
        .set_counters(cave, CounterKind::Luck, 1)
        .unwrap();
    assert!(!payable(&mut g, symbols(&[ManaColor::Colorless])));
    for color in [ManaColor::White, ManaColor::Blue, ManaColor::Green] {
        assert!(payable(&mut g, symbols(&[color])), "{color:?}");
    }
    pay(&mut g, symbols(&[ManaColor::Red]));

    g.s.board()
        .set_counters(cave, CounterKind::Luck, 0)
        .unwrap();
    assert!(payable(&mut g, symbols(&[ManaColor::Colorless])));
    assert!(!payable(&mut g, symbols(&[ManaColor::Red])));
}

#[test]
fn a_mana_ability_makes_two_while_a_card_is_exiled_with_its_permanent() {
    let mut g = game();
    let labyrinth = g.give(g.me, LABYRINTH.name, Zone::Hand);
    g.give(g.me, TRINKET.name, Zone::Hand);
    g.pick(cast(labyrinth));
    g.pass_both();
    let exiled = g.s.in_zone(Zone::Exile).count();
    assert_eq!(exiled, 0, "the enters trigger is still on the stack");
    assert!(!payable(&mut g, ManaCost::new(0, [0, 0, 0, 0, 0, 2])));
    assert!(payable(&mut g, symbols(&[ManaColor::Colorless])));
    g.pass_both();
    assert_eq!(g.s.in_zone(Zone::Exile).count(), 1);
    assert!(payable(&mut g, ManaCost::new(0, [0, 0, 0, 0, 0, 2])));
    assert!(!payable(&mut g, ManaCost::new(1, [0, 0, 0, 0, 0, 2])));
    let paid = pay(&mut g, ManaCost::new(0, [0, 0, 0, 0, 0, 2]));
    assert!(paid.object(labyrinth).is_tapped());
}

/// Puts a Mox, a Treasure and, when `third` is set, an artifact with no ability onto the
/// battlefield, for a player who taps their own mana, so priority offers their mana abilities.
fn artifacts(third: bool) -> (Game, Slot, Slot) {
    let mut g = game();
    g.s.set_profile(Profile {
        taps_mana: Some(g.me),
        full_control: Some(g.me),
        ..Profile::EXACT
    });
    let mox = g.give(g.me, MOX.name, Zone::Battlefield);
    let treasure = g.give(g.me, TREASURE.name, Zone::Battlefield);
    if third {
        g.give(g.me, TRINKET.name, Zone::Battlefield);
    }
    (g, mox, treasure)
}

/// The Mox's mana ability, as priority offers it.
fn activate(mox: Slot) -> Opt {
    Opt::Activate {
        slot: mox,
        ability: ObjectAbility::Own(AbilityIx::new(0)),
    }
}

#[test]
fn a_mana_ability_with_a_count_condition_is_offered_only_while_the_count_holds() {
    let (mut g, mox, _) = artifacts(false);
    assert!(!offers(&mut g, activate(mox)));
    assert!(payable(&mut g, symbols(&[ManaColor::White])));
    assert!(!payable(
        &mut g,
        symbols(&[ManaColor::White, ManaColor::Blue])
    ));

    let (mut g, mox, treasure) = artifacts(true);
    assert!(offers(&mut g, activate(mox)));
    // The plan activates the Mox before it sacrifices the Treasure, the third artifact.
    assert!(payable(
        &mut g,
        symbols(&[ManaColor::White, ManaColor::Blue])
    ));
    let paid = pay(&mut g, symbols(&[ManaColor::White, ManaColor::Blue]));
    assert!(paid.object(mox).is_tapped());
    assert_eq!(paid.object(treasure).zone(), Zone::Graveyard);
}

#[test]
fn sacrificing_the_third_artifact_first_leaves_the_condition_unmet() {
    let (mut g, mox, treasure) = artifacts(true);
    assert!(offers(&mut g, activate(mox)));
    g.pick(Opt::Mana {
        slot: treasure,
        color: ManaColor::White,
    });
    assert_eq!(g.s.object(treasure).zone(), Zone::Graveyard);
    assert_eq!(g.s.player(g.me).mana().amounts(), [1, 0, 0, 0, 0, 0]);
    assert!(!offers(&mut g, activate(mox)));
    assert!(!payable(
        &mut g,
        symbols(&[ManaColor::White, ManaColor::Blue])
    ));
}

static COLOR_SPELL: CardDef = vellum_card::prelude::card(
    "Test One Color Spell",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::INSTANT)
        .abilities(&[Ability::spell().effect(&sequence(&[
            add_mana_of_one_color(
                you(),
                Amount::Count(&permanents_controlled_by(
                    &Players::You,
                    Filter::Types(Types::ARTIFACT),
                )),
            ),
            if_then(Condition::Did, &gain_life(you(), 2)),
        ]))])],
);

#[test]
fn one_color_mana_asks_once_and_sets_did_only_for_a_positive_amount() {
    static CARDS: CardTable = CardTable::new(&[&COLOR_SPELL, &TRINKET, &super::LAND]);
    const DECK: &[(u8, &str)] = &[
        (1, COLOR_SPELL.name),
        (3, TRINKET.name),
        (20, super::LAND.name),
    ];
    for amount in [0, 3] {
        let mut game = Game::with(&CARDS, DECK, Profile::EXACT);
        for _ in 0..amount {
            game.give(game.me, TRINKET.name, Zone::Battlefield);
        }
        let life_before = game.s.player(game.me).life();
        let spell = game.give(game.me, COLOR_SPELL.name, Zone::Hand);
        game.pick(cast(spell));
        game.pass_both();

        let decision = game.current();
        if amount == 0 {
            assert_ne!(decision.prompt.purpose, Purpose::ManaColor);
        } else {
            assert_eq!(decision.prompt.purpose, Purpose::ManaColor);
            assert_eq!(decision.prompt.count, 3);
            assert_eq!(decision.len(), 5);
            game.pick(Opt::Number(ManaColor::Blue.index() as u8));
            assert_ne!(game.current().prompt.purpose, Purpose::ManaColor);
        }
        for color in ManaColor::ALL {
            assert_eq!(
                game.s.player(game.me).mana()[color],
                if color == ManaColor::Blue { amount } else { 0 },
            );
        }
        assert_eq!(
            game.s.player(game.me).life(),
            life_before + if amount == 0 { 0 } else { 2 },
        );
    }
}
