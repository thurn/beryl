//! Replacement effects applied to a proposal before it changes the state ([CR 616.1]): "If
//! two or more replacement and/or prevention effects are attempting to modify the way an event
//! affects an object or player, the affected object's controller (or its owner if it has no
//! controller) or the affected player chooses one to apply".
//!
//! [CR 616.1]: https://yawgatog.com/resources/magic-rules/#R6161

use vellum_card::effect::build::{create_tokens, draw, each_player, hand_of, win_game, you};
use vellum_card::{Amount, Comparison, Condition, CounterKind, FaceDownWay};

use crate::facade::actions::destroy::destroy;
use crate::facade::actions::manifest::manifest;
use crate::facade::bitboard::Bitboard;
use crate::facade::card::{
    Ability, CardDef, Face, Players, Purpose, Replaced, Replacement, Rewrite, Types,
};
use crate::facade::continuous;
use crate::facade::decision::{Choice, DecisionKind, Opt};
use crate::facade::filter::Filter;
use crate::facade::fixed::Full;
use crate::facade::game::Game;
use crate::facade::ids::Seat;
use crate::facade::replacement::event::{Event, Reason, Sink, TokenEntry};
use crate::facade::state::{
    Continuous, Duration, LayerChange, MoveReplacement, TurnStep, Zone, ZoneKey,
};
use crate::facade::table::TableError;
use crate::facade::zones::drawing;
use crate::facade::{
    CardTable, GameTable, Outcome, Profile, Replay, Scratch, State, apply, continuous::layers,
    zones, zones::library, zones::tokens,
};
use vellum_kernel::format::Format;
use vellum_kernel::replacement::Unreplaced;

use super::events::{put, with_game};
use super::{LAND, decide};

/// "If a card or token would be put into a graveyard from anywhere, exile it instead."
pub(super) static REST: CardDef = CardDef {
    name: "Test Rest",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::ENCHANTMENT,
        abilities: &[Ability::replacing(&Replacement::put_into(
            &Filter::Any,
            Zone::Graveyard,
            Zone::Exile,
        ))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

pub(super) static VOID: CardDef = CardDef {
    name: "Test Void",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::ENCHANTMENT,
        abilities: &[Ability::replacing(&Replacement::put_into_with_counter(
            &Filter::All(&[
                Filter::Owned(&Players::EachOpponent),
                Filter::Not(&Filter::Token),
            ]),
            Zone::Graveyard,
            Zone::Exile,
            CounterKind::Void,
        ))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static BEAR: CardDef = CardDef {
    name: "Test Bear",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        power: Some(2),
        toughness: Some(2),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// "If an opponent would draw a card, you win the game instead."
static WATCH: CardDef = CardDef {
    name: "Test Watch",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::ENCHANTMENT,
        abilities: &[
            Ability::replacing(&Replacement::draws(Players::EachOpponent)).effect(&win_game(you())),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// A move replaced by a rewrite of entering, which the engine has no code for.
static TANGLE: CardDef = CardDef {
    name: "Test Tangle",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::ENCHANTMENT,
        abilities: &[Ability::replacing(&Replacement {
            replaces: Replaced::PutInto(&Filter::Any, Zone::Graveyard),
            rewrite: Rewrite::EntersTapped,
        })],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// "If a card would be put into a graveyard, put it into a graveyard instead": no change.
static ECHO: CardDef = CardDef {
    name: "Test Echo",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::ENCHANTMENT,
        abilities: &[Ability::replacing(&Replacement::put_into(
            &Filter::Any,
            Zone::Graveyard,
            Zone::Graveyard,
        ))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// "If a nontoken creature would enter and it wasn't cast, exile it instead."
static PRIEST: CardDef = CardDef {
    name: "Test Priest",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        power: Some(2),
        toughness: Some(2),
        abilities: &[Ability::replacing(&Replacement::enters_not_cast(
            &Filter::All(&[Filter::Not(&Filter::Token), Filter::Types(Types::CREATURE)]),
            Zone::Exile,
        ))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// A 1/1 token created by [`MAKE_TOKEN`].
static TOKEN: CardDef = CardDef {
    name: "Test Token",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        power: Some(1),
        toughness: Some(1),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// "If an effect would create one or more tokens under your control, it creates twice that many
/// of those tokens instead."
static DOUBLE_TOKENS: CardDef = CardDef {
    name: "Test Double Tokens",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::ENCHANTMENT,
        abilities: &[Ability::replacing(&Replacement::tokens_created(
            Players::You,
            Rewrite::Multiply(2),
        ))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// "If an effect would create one or more tokens under your control, it creates those tokens
/// plus an additional token instead."
static PLUS_ONE_TOKEN: CardDef = CardDef {
    name: "Test Plus One Token",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::ENCHANTMENT,
        abilities: &[Ability::replacing(&Replacement::tokens_created(
            Players::You,
            Rewrite::Plus(1),
        ))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// Free sorcery that creates one [`TOKEN`].
static MAKE_TOKEN: CardDef = CardDef {
    name: "Test Make Token",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::SORCERY,
        abilities: &[Ability::spell().effect(&create_tokens(you(), &TOKEN, 1))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[&TOKEN],
};

static CARDS: CardTable = CardTable::new(&[
    &LAND,
    &REST,
    &VOID,
    &BEAR,
    &WATCH,
    &TANGLE,
    &ECHO,
    &PRIEST,
    &DOUBLE_TOKENS,
    &PLUS_ONE_TOKEN,
    &MAKE_TOKEN,
]);

/// A game in the first player's main phase, each deck holding two Rests, three Bears, a Watch
/// and a Priest.
fn game() -> (GameTable, State) {
    let deck: &[(u8, &str)] = &[
        (2, "Test Rest"),
        (3, "Test Bear"),
        (1, "Test Watch"),
        (1, "Test Priest"),
        (9, "Test Land"),
    ];
    let t = GameTable::new(Format::CONSTRUCTED, &CARDS, [deck, deck]).unwrap();
    let mut s = State::new(&t, 3, Profile::EXACT).unwrap();
    s.board().begin_at(1, Seat::P0, TurnStep::PrecombatMain);
    layers::refresh(&mut s, &t, &mut Sink::off()).unwrap();
    (t, s)
}

/// A token that would be put into a graveyard is exiled, as a card is: "a card or token".
#[test]
fn a_token_that_would_die_is_exiled() {
    let (t, mut s) = game();
    let mut x = Scratch::new();
    let p = Seat::P0;
    put(&t, &mut s, &mut x, p, "Test Rest");
    let bear = put(&t, &mut s, &mut x, p, "Test Bear");
    let values = s.copiable(bear);
    let mut token = None;
    with_game(&t, &mut s, &mut x, bear, |game, resolution| {
        let how = TokenEntry::default();
        let made = tokens::create(game, resolution.controller(), values, 1, how).unwrap();
        token = made.sole();
        let token = game.state.object_ref(token.unwrap());
        destroy(game, game.state().permanent(token).unwrap()).unwrap();
    });
    assert_eq!(s.object(token.unwrap()).zone(), Zone::Exile);
}

/// The replacements are found before any object of a batch moves, so Rest destroyed with a
/// creature exiles both, itself among them; with Rest gone, a creature goes to the graveyard.
#[test]
fn a_batch_is_replaced_as_it_was_before_it_moved() {
    let (t, mut s) = game();
    let mut x = Scratch::new();
    let p = Seat::P0;
    let rest = put(&t, &mut s, &mut x, p, "Test Rest");
    let bear = put(&t, &mut s, &mut x, p, "Test Bear");
    let other = put(&t, &mut s, &mut x, Seat::P1, "Test Bear");
    let batch = Bitboard::single(rest) | Bitboard::single(bear);
    let mut game = Game::new(&mut s, &t, &mut x.events);
    zones::move_all(&mut game, batch, Zone::Graveyard, Reason::Destroy).unwrap();
    assert_eq!(s.object(rest).zone(), Zone::Exile);
    assert_eq!(s.object(bear).zone(), Zone::Exile);
    let mut game = Game::new(&mut s, &t, &mut x.events);
    let other = Bitboard::single(other);
    zones::move_all(&mut game, other, Zone::Graveyard, Reason::Destroy).unwrap();
    assert_eq!(s.object(other.sole().unwrap()).zone(), Zone::Graveyard);
}

/// Two Rests and an "exile it instead" effect on the creature all put it into exile: they
/// are one candidate, applied together, and the creature is exiled once.
#[test]
fn replacements_putting_an_object_into_the_same_zone_are_one() {
    let (t, mut s) = game();
    let mut x = Scratch::new();
    let p = Seat::P0;
    put(&t, &mut s, &mut x, p, "Test Rest");
    let rest = put(&t, &mut s, &mut x, p, "Test Rest");
    let bear = put(&t, &mut s, &mut x, p, "Test Bear");
    let bear_ref = s.object_ref(bear);
    with_game(&t, &mut s, &mut x, rest, |game, resolution| {
        let exile = Continuous::Move(bear_ref, MoveReplacement::ExileInsteadOfGraveyard);
        continuous::start(game, resolution, exile, Duration::EndOfTurn).unwrap();
        destroy(game, game.state().permanent(bear_ref).unwrap()).unwrap();
    });
    assert_eq!(s.object(bear).zone(), Zone::Exile);
}

/// "As long as you have one or fewer cards in hand, if you would draw one or more cards,
/// you draw that many cards plus one instead."
static EXTRA_DRAW: CardDef = CardDef {
    name: "Test Extra Draw",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::ENCHANTMENT,
        abilities: &[
            Ability::replacing(&Replacement::draws_plus(Players::You, 1)).only_if(
                &Condition::Compare(
                    Amount::Count(&hand_of(&Players::You)),
                    Comparison::AtMost,
                    Amount::Fixed(1),
                ),
            ),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static TAKE_DRAW: CardDef = CardDef {
    name: "Test Take Draw",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::ENCHANTMENT,
        abilities: &[
            Ability::replacing(&Replacement::draws_except_first_in_draw_step(
                Players::EachOpponent,
            ))
            .effect(&draw(you(), 1)),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static DOUBLE_DRAW: CardDef = CardDef {
    name: "Test Double Draw",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::ENCHANTMENT,
        abilities: &[Ability::replacing(&Replacement::draws(Players::You)).effect(&draw(you(), 2))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

fn draw_game(copies: u8, other: Option<(Seat, &'static CardDef)>) -> (GameTable, State, Scratch) {
    static CARDS: CardTable = CardTable::new(&[&LAND, &EXTRA_DRAW, &TAKE_DRAW, &DOUBLE_DRAW]);
    let p = Seat::P0;
    let q = Seat::P1;
    let mut decks = [vec![(12, LAND.name)], vec![(12, LAND.name)]];
    decks[p.index()].push((copies, EXTRA_DRAW.name));
    if let Some((owner, def)) = other {
        decks[owner.index()].push((1, def.name));
    }
    let t = GameTable::new(
        Format::CONSTRUCTED,
        &CARDS,
        [&decks[p.index()], &decks[q.index()]],
    )
    .unwrap();
    let mut s = State::new(&t, 3, Profile::EXACT).unwrap();
    let mut x = Scratch::recording();
    s.board().begin_at(3, p, TurnStep::PrecombatMain);
    for _ in 0..copies {
        put(&t, &mut s, &mut x, p, EXTRA_DRAW.name);
    }
    if let Some((owner, def)) = other {
        put(&t, &mut s, &mut x, owner, def.name);
    }
    x.events.drain();
    (t, s, x)
}

fn hand_size(s: &State, player: Seat) -> u32 {
    s.zone(ZoneKey::Of(player, Zone::Hand)).count()
}

#[test]
fn draw_count_rewrites_the_whole_instruction_only_with_a_small_hand() {
    let p = Seat::P0;
    for (already, count, expected) in [(0, 0, 0), (0, 1, 2), (0, 3, 4), (1, 3, 4), (2, 3, 3)] {
        let (t, mut s, mut x) = draw_game(1, None);
        s.draw_n(&mut x.events, p, already).unwrap();
        x.events.drain();
        drawing::draw(&mut Game::new(&mut s, &t, &mut x.events), p, count).unwrap();
        assert_eq!(hand_size(&s, p), u32::from(already + expected));
        let draws: Vec<_> = x
            .events
            .events()
            .iter()
            .filter_map(|event| match event {
                Event::Draw { player, cards } if *player == p => Some(*cards),
                _ => None,
            })
            .collect();
        assert_eq!(
            draws,
            if expected == 0 {
                vec![]
            } else {
                vec![expected]
            }
        );
    }
}

#[test]
fn draw_count_rewrites_the_draw_step_action() {
    let (t, mut s, mut x) = draw_game(1, None);
    crate::facade::turn::begin_step(&mut s, &t, &mut x.events, TurnStep::Draw).unwrap();
    assert_eq!(hand_size(&s, Seat::P0), 2);
}

#[test]
fn draw_count_uses_both_permanents_once_and_only_for_their_controller() {
    let (t, mut s, mut x) = draw_game(2, None);
    let p = Seat::P0;
    drawing::draw(&mut Game::new(&mut s, &t, &mut x.events), p, 3).unwrap();
    assert_eq!(hand_size(&s, p), 5);
    assert!(x.events.applied.is_empty());
    let q = Seat::P1;
    drawing::draw(&mut Game::new(&mut s, &t, &mut x.events), q, 1).unwrap();
    assert_eq!(hand_size(&s, q), 1);
}

#[test]
fn draw_count_rewrites_before_each_draw_is_redirected() {
    let (t, mut s, mut x) = draw_game(1, Some((Seat::P1, &TAKE_DRAW)));
    drawing::draw(&mut Game::new(&mut s, &t, &mut x.events), Seat::P0, 3).unwrap();
    assert_eq!(hand_size(&s, Seat::P0), 0);
    assert_eq!(hand_size(&s, Seat::P1), 4);
}

#[test]
fn draw_count_cannot_apply_again_to_a_draw_caused_by_a_per_card_replacement() {
    let p = Seat::P0;
    let (t, mut s, mut x) = draw_game(1, Some((p, &DOUBLE_DRAW)));
    drawing::draw(&mut Game::new(&mut s, &t, &mut x.events), p, 2).unwrap();
    assert_eq!(hand_size(&s, p), 6);
    assert!(x.events.applied.is_empty());
}

#[test]
fn draw_count_rewrites_each_players_whole_instruction_in_a_shared_deck() {
    static CARDS: CardTable = CardTable::new(&[&LAND, &EXTRA_DRAW]);
    static DRAW: Ability =
        Ability::activated(vellum_card::Cost::NONE).effect(&draw(each_player(), 3));
    let deck = [(12, LAND.name), (1, EXTRA_DRAW.name)];
    let t = GameTable::new(Format::SHARED_DECK, &CARDS, [&deck, &[]]).unwrap();
    let mut s = State::new(&t, 3, Profile::EXACT).unwrap();
    let mut x = Scratch::recording();
    let p = Seat::P0;
    s.board().begin_at(3, p, TurnStep::PrecombatMain);
    let slot = s
        .library(p)
        .iter()
        .copied()
        .find(|&slot| s.definition_name(&t, slot) == EXTRA_DRAW.name)
        .unwrap();
    crate::facade::replacement::event::move_one_by(
        &mut s,
        &t,
        &mut x.events,
        p,
        slot,
        Zone::Battlefield,
        Reason::Effect,
    )
    .unwrap();
    let source = s.object_ref(slot);
    x.events.drain();
    assert!(super::effects::resolve(&t, &mut s, &mut x, source, &DRAW, &[], &[]).is_none());
    let drawers: Vec<_> = x
        .events
        .events()
        .iter()
        .filter_map(|event| match event {
            Event::Draw { player, cards: 1 } => Some(*player),
            _ => None,
        })
        .collect();
    let q = Seat::P1;
    assert_eq!(drawers, [p, q, p, q, p, q, p]);
    assert_eq!(hand_size(&s, p), 4);
    assert_eq!(hand_size(&s, q), 3);
}

/// A replacement of an opponent's draws replaces the opponent's draws, not its controller's.
#[test]
fn a_replacement_of_an_opponents_draws() {
    let (t, mut s) = game();
    let mut x = Scratch::new();
    put(&t, &mut s, &mut x, Seat::P0, "Test Watch");
    drawing::draw(&mut Game::new(&mut s, &t, &mut x.events), Seat::P0, 1).unwrap();
    assert_eq!(s.outcome(), None);
    drawing::draw(&mut Game::new(&mut s, &t, &mut x.events), Seat::P1, 1).unwrap();
    assert_eq!(s.outcome(), Some(Outcome::Win(Seat::P0)));
}

/// The player who now controls a draw replacement is the one whose opponents it affects
/// ([CR 109.5]): "The words “you” and “your” on an object refer to the object’s controller".
///
/// [CR 109.5]: https://yawgatog.com/resources/magic-rules/#R1095
#[test]
fn a_draw_replacement_reads_the_current_controller() {
    let (t, mut s) = game();
    let mut x = Scratch::new();
    let watch = put(&t, &mut s, &mut x, Seat::P0, "Test Watch");
    let (card, _) = s.definition(watch).record(&t);
    let control = Continuous::Layer(
        s.permanent_at(watch).unwrap(),
        LayerChange::Control(Seat::P1),
    );
    s.start_effect(card, control, Duration::EndOfTurn).unwrap();

    drawing::draw(&mut Game::new(&mut s, &t, &mut x.events), Seat::P0, 1).unwrap();
    assert_eq!(s.outcome(), Some(Outcome::Win(Seat::P1)));
}

/// The card table refuses a replacement of a move that the engine has no code for: a rewrite
/// of entering, or one that puts the object where it was going anyway.
#[test]
fn a_table_refuses_a_replacement_of_a_move_the_engine_cannot_do() {
    for card in ["Test Tangle", "Test Echo"] {
        let table = GameTable::new(
            Format::CONSTRUCTED,
            &CARDS,
            [&[(1, card)], &[(1, "Test Land")]],
        );
        let unreplaced = Unreplaced::Rewrite;
        assert_eq!(
            table.err(),
            Some(TableError::Replacement { card, unreplaced })
        );
    }
}

/// A land manifested while a Priest is on the battlefield would be a face-down 2/2 creature
/// there, which wasn't cast, so it is exiled instead ([CR 614.12]): "check the characteristics
/// of the permanent as it would exist on the battlefield". It is no face-down permanent, so
/// both players saw it go to exile ([CR 400.2]): "Public zones are zones in which all players
/// can see the cards' faces".
///
/// [CR 614.12]: https://yawgatog.com/resources/magic-rules/#R61412
/// [CR 400.2]: https://yawgatog.com/resources/magic-rules/#R4002
#[test]
fn a_card_manifested_under_a_priest_is_exiled_face_up() {
    let (t, mut s) = game();
    let mut x = Scratch::new();
    let p = Seat::P0;
    let priest = put(&t, &mut s, &mut x, p, "Test Priest");
    let card = library::top(&s, p, 1).sole().unwrap();
    with_game(&t, &mut s, &mut x, priest, |game, _| {
        manifest(game, card, p, FaceDownWay::Manifest, true).unwrap();
    });
    assert_eq!(s.object(card).zone(), Zone::Exile);
    assert_eq!(s.who_knows(card), s.players());
}

/// With both a multiplier (`Multiply(2)`) and an addition (`Plus(1)`), the player who would
/// control the tokens chooses which applies first (CR 616.1), giving 3 (`1 * 2 + 1`) or 4
/// (`(1 + 1) * 2`).
#[test]
fn multiply_and_plus_token_replacements_ask_and_give_both_answers() {
    let deck: &[(u8, &str)] = &[
        (1, "Test Double Tokens"),
        (1, "Test Plus One Token"),
        (1, "Test Make Token"),
        (9, "Test Land"),
    ];
    let t = GameTable::new(Format::CONSTRUCTED, &CARDS, [deck, deck]).unwrap();
    let mut s = State::new(&t, 3, Profile::EXACT).unwrap();
    s.board().begin_at(1, Seat::P0, TurnStep::PrecombatMain);
    let mut x = Scratch::new();
    let doubler = put(&t, &mut s, &mut x, Seat::P0, "Test Double Tokens");
    let adder = put(&t, &mut s, &mut x, Seat::P0, "Test Plus One Token");
    let spell = s
        .library(Seat::P0)
        .iter()
        .copied()
        .find(|&slot| t.def(s.definition(slot).record(&t).0).name == "Test Make Token")
        .unwrap();
    s.move_object(
        &mut Sink::off(),
        spell,
        Zone::Hand,
        crate::facade::zone::Place::Top,
    )
    .unwrap();
    layers::refresh(&mut s, &t, &mut Sink::off()).unwrap();

    // Cast the free sorcery and let it resolve up to the replacement order choice.
    let d = decide(&t, &mut s);
    let cast = (0..d.len() as u16)
        .find(|&i| {
            matches!(
                d.candidates.option(Choice(i)),
                Some(Opt::Cast { slot, .. }) if slot == spell
            )
        })
        .unwrap();
    apply(&mut s, &t, &mut x, &mut Replay, Choice(cast));
    let d = loop {
        let d = decide(&t, &mut s);
        if d.kind != DecisionKind::Priority {
            break d;
        }
        let pass = (0..d.len() as u16)
            .find(|&i| matches!(d.candidates.option(Choice(i)), Some(Opt::Pass)))
            .unwrap();
        apply(&mut s, &t, &mut x, &mut Replay, Choice(pass));
    };
    assert_eq!(
        (d.kind, d.prompt.purpose, d.player, d.len()),
        (DecisionKind::ChooseObject, Purpose::Replace, Seat::P0, 2)
    );

    let count_tokens = |s: &State| {
        s.battlefield()
            .iter()
            .filter(|&&slot| t.def(s.definition(slot).record(&t).0).name == "Test Token")
            .count()
    };

    // Doubler first: 1 * 2 + 1 = 3.
    let mut s_mul = s;
    let pick_mul = (0..d.len() as u16)
        .find(|&i| d.candidates.option(Choice(i)) == Some(Opt::Object(doubler)))
        .unwrap();
    apply(&mut s_mul, &t, &mut x, &mut Replay, Choice(pick_mul));
    assert_eq!(count_tokens(&s_mul), 3);

    // Adder first: (1 + 1) * 2 = 4.
    let mut s_add = s;
    let pick_add = (0..d.len() as u16)
        .find(|&i| d.candidates.option(Choice(i)) == Some(Opt::Object(adder)))
        .unwrap();
    apply(&mut s_add, &t, &mut x, &mut Replay, Choice(pick_add));
    assert_eq!(count_tokens(&s_add), 4);
}

/// Doubling 200 tokens overflows `u8` and returns [`Full`] in `Small` instead of saturating.
#[test]
fn doubling_two_hundred_tokens_is_full_in_small() {
    let deck: &[(u8, &str)] = &[
        (1, "Test Double Tokens"),
        (1, "Test Bear"),
        (9, "Test Land"),
    ];
    let t = GameTable::new(Format::CONSTRUCTED, &CARDS, [deck, deck]).unwrap();
    let mut s = State::new(&t, 3, Profile::EXACT).unwrap();
    s.board().begin_at(1, Seat::P0, TurnStep::PrecombatMain);
    let mut x = Scratch::new();
    put(&t, &mut s, &mut x, Seat::P0, "Test Double Tokens");
    let bear = put(&t, &mut s, &mut x, Seat::P0, "Test Bear");
    let values = s.copiable(bear);
    let mut result = Ok(Bitboard::EMPTY);
    with_game(&t, &mut s, &mut x, bear, |game, _| {
        result = tokens::create(game, Seat::P0, values, 200, TokenEntry::default());
    });
    assert_eq!(result, Err(Full::here()));
}

#[test]
fn redirecting_to_exile_with_a_counter_is_distinct_from_plain_exile() {
    let deck = [
        (2, "Test Void"),
        (1, "Test Rest"),
        (1, "Test Bear"),
        (9, "Test Land"),
    ];
    let t = GameTable::new(Format::CONSTRUCTED, &CARDS, [&deck, &deck]).unwrap();
    let mut s = State::new(&t, 3, Profile::EXACT).unwrap();
    s.board().begin_at(1, Seat::P0, TurnStep::PrecombatMain);
    let mut x = Scratch::new();
    let void = put(&t, &mut s, &mut x, Seat::P0, "Test Void");
    put(&t, &mut s, &mut x, Seat::P0, "Test Void");
    let rest = put(&t, &mut s, &mut x, Seat::P0, "Test Rest");
    let bear = put(&t, &mut s, &mut x, Seat::P1, "Test Bear");
    let batch = Bitboard::single(bear);
    x.events.asking.begin(&[], true).unwrap();
    assert!(
        zones::move_all(
            &mut Game::new(&mut s, &t, &mut x.events),
            batch,
            Zone::Graveyard,
            Reason::Destroy,
        )
        .is_err()
    );
    let choice = x.events.asking.end().unwrap();
    assert_eq!(
        (
            choice.kind,
            choice.prompt.purpose,
            choice.player,
            choice.len()
        ),
        (DecisionKind::ChooseObject, Purpose::Replace, Seat::P1, 2)
    );
    assert_eq!(s.object(bear).zone(), Zone::Battlefield);

    for (replacement, counters) in [(void, 1), (rest, 0)] {
        let mut state = s;
        let index = (0..2)
            .find(|&i| choice.candidates.option(Choice(i)) == Some(Opt::Object(replacement)))
            .unwrap();
        x.events
            .asking
            .begin(&[index.try_into().unwrap()], true)
            .unwrap();
        zones::move_all(
            &mut Game::new(&mut state, &t, &mut x.events),
            batch,
            Zone::Graveyard,
            Reason::Destroy,
        )
        .unwrap();
        assert!(x.events.asking.end().is_none());
        assert_eq!(state.object(bear).zone(), Zone::Exile);
        assert_eq!(state.counters_of(bear, CounterKind::Void), counters);
    }
}

#[test]
fn exile_counters_follow_a_move_from_hand_library_or_battlefield_but_not_a_token() {
    let deck = [(1, "Test Void"), (4, "Test Bear"), (9, "Test Land")];
    let t = GameTable::new(Format::CONSTRUCTED, &CARDS, [&deck, &deck]).unwrap();
    let mut s = State::new(&t, 3, Profile::EXACT).unwrap();
    s.board().begin_at(1, Seat::P0, TurnStep::PrecombatMain);
    let mut x = Scratch::new();
    put(&t, &mut s, &mut x, Seat::P0, "Test Void");
    let source = put(&t, &mut s, &mut x, Seat::P1, "Test Bear");
    let values = s.copiable(source);
    for from in [Zone::Hand, Zone::Library, Zone::Battlefield] {
        let bear = super::events::find(&s, &t, Seat::P1, "Test Bear");
        crate::facade::replacement::event::move_one(
            &mut s,
            &t,
            &mut x.events,
            bear,
            from,
            Reason::Effect,
        )
        .unwrap();
        assert_eq!(s.object(bear).zone(), from);
        zones::move_all(
            &mut Game::new(&mut s, &t, &mut x.events),
            Bitboard::single(bear),
            Zone::Graveyard,
            Reason::Effect,
        )
        .unwrap();
        assert_eq!(s.object(bear).zone(), Zone::Exile);
        assert_eq!(s.counters_of(bear, CounterKind::Void), 1);
    }
    with_game(&t, &mut s, &mut x, source, |game, resolution| {
        let made = tokens::create(
            game,
            resolution.controller(),
            values,
            1,
            TokenEntry::default(),
        )
        .unwrap();
        let token = made.sole().unwrap();
        let permanent = game.state().permanent_at(token).unwrap();
        destroy(game, permanent).unwrap();
        assert_eq!(game.state().object(token).zone(), Zone::Graveyard);
    });
}
