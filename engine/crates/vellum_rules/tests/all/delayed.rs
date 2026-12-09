//! Delayed triggered abilities that carry an object ([CR 603.7c]): "A delayed triggered
//! ability that refers to a particular object still affects it even if the object changes
//! characteristics. However, if that object is no longer in the zone it's expected to be in at
//! the time the delayed triggered ability resolves, the ability won't affect it." A test-only
//! Flickerwisp exiles a permanent as it enters and returns that card to the battlefield under
//! its owner's control at the beginning of the next end step.
//!
//! [CR 603.7c]: https://yawgatog.com/resources/magic-rules/#R6037c

use vellum_card::effect::build::{
    carried_object, carried_objects_you_control, create_copy, create_copy_except, delay_with,
    exile, modify, return_to_battlefield, sacrifice, sequence, target, those, you,
};

use vellum_card::definition::Shape;
use vellum_card::{
    CopyChange, CopyException, Cost, Duration, ExceptIx, Keywords, Modification, Replacement,
    Rewrite,
};

use super::LAND;
use super::cast::{BEAR, Game};
use super::effects::resolve;
use super::events::with_game;
use crate::facade::card::{
    Ability, CardDef, Face, FaceIx, Players, SpecIx, TargetSpec, Trigger, Types,
};
use crate::facade::decision::Opt;
use crate::facade::filter::Filter;
use crate::facade::ids::Slot;
use crate::facade::replacement::event::{self, Reason};
use crate::facade::resolution::Resolution;
use crate::facade::state::{Target, TurnStep, Zone};
use crate::facade::{CardTable, Choice, DecisionKind, Decklist, Profile, zones};

/// "When this creature enters, exile another target permanent. Return that card to the
/// battlefield under its owner's control at the beginning of the next end step."
static FLICKERWISP: CardDef = CardDef {
    name: "Test Flickerwisp",
    shape: vellum_card::definition::Shape::Single,
    tokens: &[],
    faces: &[Face {
        types: Types::CREATURE,
        power: Some(3),
        toughness: Some(1),
        abilities: &[
            Ability::triggered(&Trigger::ENTERS)
                .targeting(&[TargetSpec::permanent(Filter::Any).other()])
                .effect(&sequence(&[exile(target()), delay_with(1, those())])),
            Ability::triggered(&Trigger::step(TurnStep::End, Players::EachPlayer).next())
                .effect(&return_to_battlefield(carried_object())),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
};

static CARDS: CardTable = CardTable::new(&[&LAND, &BEAR, &FLICKERWISP]);
const DECK: &Decklist = &[(30, "Test Land"), (5, "Test Bear"), (5, "Test Flickerwisp")];

/// Puts a Test Flickerwisp of the starting player's onto the battlefield and resolves its
/// enters ability, targeting `permanent`.
fn flicker(g: &mut Game, permanent: Slot) {
    let wisp = g.give(g.me, "Test Flickerwisp", Zone::Library);
    event::move_one(
        &mut g.s,
        &g.t,
        &mut g.x.events,
        wisp,
        Zone::Battlefield,
        Reason::Effect,
    )
    .unwrap();
    // A target that is the only one legal is chosen without asking.
    if g.decide().kind == DecisionKind::Target {
        g.pick_object(permanent);
    }
    while !g.s.stack().is_empty() || !g.s.triggers().is_empty() {
        g.choose(Choice(0));
    }
    // State-based actions are checked before the next decision.
    assert_eq!(g.decide().kind, DecisionKind::Priority);
    assert_eq!(g.s.delayed().len(), 1, "the return waits for the end step");
}

/// Changes the game as an ability of `source` does, then brings the layers up to date.
fn with_game_at(
    g: &mut Game,
    source: Slot,
    body: impl FnOnce(&mut crate::facade::game::Game, &mut Resolution),
) {
    crate::facade::continuous::layers::refresh(&mut g.s, &g.t, &mut g.x.events).unwrap();
    with_game(&g.t, &mut g.s, &mut g.x, source, body);
    crate::facade::continuous::layers::refresh(&mut g.s, &g.t, &mut g.x.events).unwrap();
}

/// A game in the starting player's precombat main phase. Each player has a land in hand,
/// so every main phase of theirs is a decision and the game stops there.
fn game() -> Game {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    for player in [g.me, g.them] {
        g.give(player, "Test Land", Zone::Hand);
    }
    g
}

/// Passes, declares no attackers and plays no land until the turn after this one begins,
/// through this turn's end step.
fn to_next_turn(g: &mut Game) {
    let me = g.s.turn().active();
    while g.s.turn().active() == me {
        g.decide();
        g.choose(Choice(0));
    }
}

#[test]
fn a_card_that_left_exile_before_the_end_step_stays_where_it_went() {
    let mut g = game();
    let bear = g.give(g.them, "Test Bear", Zone::Battlefield);
    flicker(&mut g, bear);
    let exiled = g.s.object_ref(bear);
    let wisp =
        *g.s.battlefield()
            .iter()
            .find(|&&slot| g.s.definition_name(&g.t, slot) == "Test Flickerwisp")
            .unwrap();
    with_game_at(&mut g, wisp, |game, _| {
        zones::move_to(game, exiled, Zone::Graveyard, Reason::Effect).unwrap();
    });
    assert_eq!(g.s.object(bear).zone(), Zone::Graveyard);
    to_next_turn(&mut g);
    assert!(g.s.delayed().is_empty());
    // CR 603.7c: it is no longer in the zone it was expected to be in.
    assert_eq!(g.s.object(bear).zone(), Zone::Graveyard);
}

static COPIER: CardDef = CardDef {
    name: "Test Transforming Copier",
    shape: Shape::Transforming,
    tokens: &[],
    faces: &[
        Face::EMPTY
            .cost(vellum_card::ManaCost::NONE)
            .for_shape(Shape::Transforming, FaceIx::FRONT)
            .types(Types::CREATURE)
            .power_toughness(2, 2),
        Face::EMPTY
            .cost(vellum_card::ManaCost::NONE)
            .for_shape(Shape::Transforming, FaceIx::BACK)
            .types(Types::CREATURE)
            .power_toughness(2, 2)
            .excepts(&[CopyException(&[CopyChange::AddKeywords(Keywords::HASTE)])])
            .abilities(&[
                Ability::activated(Cost::TAP)
                    .target(&TargetSpec::creature().other())
                    .effect(&sequence(&[
                        create_copy_except(you(), target(), ExceptIx::new(0)),
                        delay_with(1, those()),
                    ])),
                Ability::triggered(&Trigger::step(TurnStep::End, Players::EachPlayer).next())
                    .effect(&sacrifice(carried_objects_you_control())),
            ]),
    ],
};

static DOUBLER: CardDef = CardDef {
    name: "Test Token Doubler",
    shape: Shape::Single,
    tokens: &[],
    faces: &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::ENCHANTMENT)
        .abilities(&[Ability::replacing(&Replacement::tokens_created(
            Players::You,
            Rewrite::Multiply(2),
        ))])],
};

fn copy_with_haste(doubled: bool) -> (Game, Slot, Vec<Slot>) {
    static CARDS: CardTable = CardTable::new(&[&LAND, &BEAR, &COPIER, &DOUBLER]);
    let mut g = Game::with(
        &CARDS,
        &[
            (30, "Test Land"),
            (5, "Test Bear"),
            (1, COPIER.name),
            (1, DOUBLER.name),
        ],
        Profile::EXACT,
    );
    for player in [g.me, g.them] {
        g.give(player, "Test Land", Zone::Hand);
    }
    let source = g.give(g.me, COPIER.name, Zone::Battlefield);
    let permanent = g.s.permanent_at(source).unwrap();
    g.s.transform_permanent(&g.t, permanent, FaceIx::BACK);
    let original = g.give(g.me, BEAR.name, Zone::Battlefield);
    if doubled {
        g.give(g.me, DOUBLER.name, Zone::Battlefield);
    }
    g.pick(Opt::Activate {
        slot: source,
        ability: vellum_card::ObjectAbility::Own(vellum_card::AbilityIx::new(0)),
    });
    if g.decide().kind == DecisionKind::Target {
        g.pick_object(original);
    }
    g.pass_both();
    let tokens =
        g.s.battlefield()
            .iter()
            .copied()
            .filter(|&slot| g.s.object(slot).is_token())
            .collect();
    (g, original, tokens)
}

#[test]
fn a_copy_of_a_token_keeps_the_back_face_copy_exception_after_ability_loss() {
    static LOSE: Ability = Ability::activated(Cost::NONE)
        .target(&TargetSpec::creature())
        .effect(&modify(
            target(),
            &[Modification::LoseAllAbilities],
            Duration::Indefinite,
        ));
    static COPY: Ability = Ability::activated(Cost::NONE)
        .target(&TargetSpec::creature())
        .effect(&create_copy(you(), target()));
    let (mut g, original, tokens) = copy_with_haste(false);
    let &[token] = tokens.as_slice() else {
        panic!("one copy")
    };
    assert!(!g.s.keywords(&g.t, original).contains(Keywords::HASTE));
    assert!(g.s.keywords(&g.t, token).contains(Keywords::HASTE));
    let source = g.s.object_ref(original);
    let targets = [Target::object(SpecIx::new(0), g.s.object_ref(token))];
    assert!(resolve(&g.t, &mut g.s, &mut g.x, source, &LOSE, &targets, &[]).is_none());
    crate::facade::continuous::layers::refresh(&mut g.s, &g.t, &mut g.x.events).unwrap();
    assert!(!g.s.keywords(&g.t, token).contains(Keywords::HASTE));

    assert!(resolve(&g.t, &mut g.s, &mut g.x, source, &COPY, &targets, &[]).is_none());
    crate::facade::continuous::layers::refresh(&mut g.s, &g.t, &mut g.x.events).unwrap();
    let later =
        *g.s.battlefield()
            .iter()
            .find(|&&slot| slot != token && g.s.object(slot).is_token())
            .unwrap();
    assert!(g.s.keywords(&g.t, later).contains(Keywords::HASTE));

    to_next_turn(&mut g);
    assert!(g.s.permanent_at(token).is_none());
    assert!(g.s.permanent_at(later).is_some());
}

#[test]
fn one_delayed_trigger_sacrifices_both_tokens_created_by_replacement() {
    let (mut g, original, tokens) = copy_with_haste(true);
    assert_eq!(tokens.len(), 2);
    assert_eq!(g.s.delayed().len(), 1);
    assert!(
        tokens
            .iter()
            .all(|&slot| g.s.keywords(&g.t, slot).contains(Keywords::HASTE))
    );
    to_next_turn(&mut g);
    assert!(g.s.delayed().is_empty());
    assert!(tokens.iter().all(|&slot| g.s.permanent_at(slot).is_none()));
    assert!(g.s.permanent_at(original).is_some());
}
