//! Day and night ([CR 732]) and the daybound and nightbound keywords ([CR 702.145]), with
//! test-only cards: when it becomes day or night, which permanents transform, and what can't
//! transform them.
//!
//! [CR 732]: https://yawgatog.com/resources/magic-rules/#R732
//! [CR 702.145]: https://yawgatog.com/resources/magic-rules/#R702145

use vellum_card::card_with_shape;
use vellum_card::definition::Shape;
use vellum_card::effect::build::{gain_life, target, transform};
use vellum_card::{Subject, Trigger, TriggerEvent};
use vellum_kernel::DayNight;

use super::LAND;
use super::cast::{Game, cast};
use crate::facade::bitboard::Bitboard;
use crate::facade::card::{
    Ability, CardDef, CastingOption, Cost, Face, FaceIx, ManaColor, ManaCost, Players, Replacement,
    TargetKind, TargetSpec, Types,
};
use crate::facade::filter::Filter;
use crate::facade::ids::{Seat, Slot};
use crate::facade::state::Zone;
use crate::facade::{CardTable, Choice, DecisionKind, Decklist, Opt, Profile};

/// The front face's "Whenever this creature enters or transforms into Test Daybound Wolf, you
/// gain 1 life." (as Brutal Cathar's trigger reads).
static ENTERS_OR_TRANSFORMS: Trigger =
    Trigger::of(TriggerEvent::EntersOrTransformsInto, Subject::This);

/// The back face's "Whenever this creature transforms into Test Nightbound Wolf, you gain 10
/// life."
static TRANSFORMS: Trigger = Trigger::of(TriggerEvent::Transforms, Subject::This);

static GAIN_ONE: vellum_card::Effect = gain_life(Players::You, 1);
static GAIN_TEN: vellum_card::Effect = gain_life(Players::You, 10);

static MORPH: [CastingOption; 1] = [CastingOption::Morph(Cost::mana(ManaCost::generic(1)))];

/// A {W} 2/2 with daybound and morph {1}, whose back face is a 3/3 with nightbound.
static WOLF: CardDef = card_with_shape(
    "Test Daybound Wolf",
    Shape::Transforming,
    &[
        Face::EMPTY
            .named("Test Daybound Wolf")
            .cost(ManaCost::new(0, [1, 0, 0, 0, 0, 0]))
            .types(Types::CREATURE)
            .power_toughness(2, 2)
            .casting(&MORPH)
            .abilities(&[
                Ability::daybound(),
                Ability::triggered(&ENTERS_OR_TRANSFORMS).effect(&GAIN_ONE),
            ])
            .for_shape(Shape::Transforming, FaceIx::FRONT),
        Face::EMPTY
            .named("Test Nightbound Wolf")
            .types(Types::CREATURE)
            .power_toughness(3, 3)
            .abilities(&[
                Ability::nightbound(),
                Ability::triggered(&TRANSFORMS).effect(&GAIN_TEN),
            ])
            .for_shape(Shape::Transforming, FaceIx::BACK),
    ],
);

/// A free instant: "You gain 1 life."
static FREE: CardDef = vellum_card::card(
    "Test Free Spell",
    &[Face::EMPTY
        .cost(ManaCost::NONE)
        .types(Types::INSTANT)
        .abilities(&[Ability::spell().effect(&GAIN_ONE)])],
);

/// A free instant: "Transform target creature." (as Moonmist's first sentence reads).
static MOONMIST: CardDef = vellum_card::card(
    "Test Moonmist",
    &[Face::EMPTY
        .cost(ManaCost::NONE)
        .types(Types::INSTANT)
        .abilities(&[Ability::spell()
            .targeting(&[TargetSpec::one(
                TargetKind::Permanent,
                Filter::Types(Types::CREATURE),
            )])
            .effect(&transform(target()))])],
);

/// A free 1/1 that may enter as a copy of a creature (as Clone does).
static CLONE: CardDef = vellum_card::card(
    "Test Clone",
    &[Face::EMPTY
        .cost(ManaCost::NONE)
        .types(Types::CREATURE)
        .power_toughness(1, 1)
        .abilities(&[Ability::replacing(&Replacement::enter_as_copy(
            &Filter::Types(Types::CREATURE),
            None,
        ))])],
);

static CARDS: CardTable = CardTable::new(&[&LAND, &WOLF, &FREE, &MOONMIST, &CLONE]);
const DECK: &Decklist = &[
    (20, LAND.name),
    (4, WOLF.name),
    (4, FREE.name),
    (2, MOONMIST.name),
    (2, CLONE.name),
];

fn game() -> Game {
    Game::with(&CARDS, DECK, Profile::EXACT)
}

/// A game in which it is `time`, with a wolf of P0's on the battlefield with `face` up.
fn with_wolf(time: DayNight, face: FaceIx) -> (Game, Slot) {
    let mut g = game();
    g.s.set_day_night(&g.t, time);
    let wolf = g.give(g.me, WOLF.name, Zone::Battlefield);
    g.s.board().set_face(wolf, face);
    (g, wolf)
}

/// `player` casts `spell` from their hand and both players pass, so that it resolves, with
/// `target` as its target when it has one.
fn cast_and_resolve(g: &mut Game, player: Seat, spell: &CardDef, target: Option<Slot>) {
    let slot = g.give(player, spell.name, Zone::Hand);
    g.pick(cast(slot));
    if let Some(target) = target
        && g.current().kind != DecisionKind::Priority
    {
        g.pick_object(target);
    }
    g.pass_both();
}

/// Answers every decision with its first option, which passes priority, until it is
/// `player`'s turn, and stops at their first decision.
fn until_turn_of(g: &mut Game, player: Seat) {
    loop {
        let _ = g.decide();
        if g.s.turn().active() == player {
            return;
        }
        g.choose(Choice(0));
    }
}

/// Resolves what is on the stack, both players passing each time, then lets the game reach
/// its next decision, checking state-based actions on the way.
fn resolve_all(g: &mut Game) {
    while !g.s.stack().is_empty() {
        g.pass_both();
    }
    let _ = g.decide();
}

fn life(g: &Game) -> i64 {
    i64::from(g.s.player(g.me).life())
}

/// The rule [CR 702.145d]: "Any time a player controls a permanent with daybound, if it's neither
/// day nor night, it becomes day." The wolf enters with its front face up and its "enters or
/// transforms into" trigger.
///
/// [CR 702.145d]: https://yawgatog.com/resources/magic-rules/#R702145d
#[test]
fn a_daybound_permanent_entering_with_neither_makes_it_day() {
    let mut g = game();
    let added = g.s.add_mana(g.me, None, ManaColor::White, 1).unwrap();
    g.x.events.push(added);
    assert_eq!(g.s.day_night(), DayNight::Neither);
    let who = g.me;
    cast_and_resolve(&mut g, who, &WOLF, None);
    let wolf = g.s.battlefield()[0];
    resolve_all(&mut g);
    assert_eq!(g.s.day_night(), DayNight::Day);
    assert_eq!(g.s.object(wolf).face(), FaceIx::FRONT);
    assert_eq!(life(&g), 21);
}

/// The rule [CR 702.145g]: "Any time a player controls a permanent with nightbound, if it's
/// neither day nor night and there are no permanents with daybound on the battlefield, it
/// becomes night."
///
/// [CR 702.145g]: https://yawgatog.com/resources/magic-rules/#R702145g
#[test]
fn a_nightbound_permanent_alone_makes_it_night() {
    let (mut g, wolf) = with_wolf(DayNight::Neither, FaceIx::BACK);
    let _ = g.decide();
    assert_eq!(g.s.day_night(), DayNight::Night);
    assert_eq!(g.s.object(wolf).face(), FaceIx::BACK);
}

/// The rule [CR 502.2]: "if it's day and the previous turn's active player didn't cast any spells
/// during that turn, it becomes night." The daybound wolf transforms, its back face's
/// "transforms into" trigger fires, and its front face's "enters or transforms into" trigger
/// does not.
///
/// [CR 502.2]: https://yawgatog.com/resources/magic-rules/#R5022
#[test]
fn a_turn_without_spells_makes_it_night_and_the_wolf_transforms() {
    let (mut g, wolf) = with_wolf(DayNight::Day, FaceIx::FRONT);
    let who = g.them;
    until_turn_of(&mut g, who);
    assert_eq!(g.s.day_night(), DayNight::Night);
    assert_eq!(g.s.object(wolf).face(), FaceIx::BACK);
    resolve_all(&mut g);
    assert_eq!(life(&g), 30);
}

/// The rule [CR 502.2]: "If it's night and the previous turn's active player cast two or more
/// spells during that turn, it becomes day." The nightbound wolf transforms to its front face, and
/// its "enters or transforms into" trigger fires.
///
/// [CR 502.2]: https://yawgatog.com/resources/magic-rules/#R5022
#[test]
fn two_spells_by_the_active_player_make_it_day() {
    let (mut g, wolf) = with_wolf(DayNight::Night, FaceIx::BACK);
    g.main(g.them);
    let who = g.them;
    cast_and_resolve(&mut g, who, &FREE, None);
    let who = g.them;
    cast_and_resolve(&mut g, who, &FREE, None);
    let who = g.me;
    until_turn_of(&mut g, who);
    assert_eq!(g.s.day_night(), DayNight::Day);
    assert_eq!(g.s.object(wolf).face(), FaceIx::FRONT);
    resolve_all(&mut g);
    assert_eq!(life(&g), 21);
}

/// See [CR 502.2]: only the spells of "the previous turn's active player" count. P1 casts two
/// spells during P0's turn, in which P0 casts one, and it stays night.
///
/// [CR 502.2]: https://yawgatog.com/resources/magic-rules/#R5022
#[test]
fn spells_cast_during_the_opponents_turn_do_not_count() {
    let (mut g, wolf) = with_wolf(DayNight::Night, FaceIx::BACK);
    let who = g.me;
    cast_and_resolve(&mut g, who, &FREE, None);
    for _ in 0..2 {
        // P0 passes, so P1 has priority with an empty stack.
        g.choose(Choice(0));
        let free = g.give(g.them, FREE.name, Zone::Hand);
        g.pick(cast(free));
        g.pass_both();
    }
    let who = g.them;
    until_turn_of(&mut g, who);
    assert_eq!(g.s.day_night(), DayNight::Night);
    assert_eq!(g.s.object(wolf).face(), FaceIx::BACK);
}

/// The rule [CR 702.145b]: "If it is night and this permanent is represented by a double-faced
/// card, it enters transformed". Neither face's trigger fires: it neither enters as the front face
/// nor transforms.
///
/// [CR 702.145b]: https://yawgatog.com/resources/magic-rules/#R702145b
#[test]
fn a_daybound_card_entering_at_night_enters_transformed() {
    let mut g = game();
    g.s.set_day_night(&g.t, DayNight::Night);
    let added = g.s.add_mana(g.me, None, ManaColor::White, 1).unwrap();
    g.x.events.push(added);
    let who = g.me;
    cast_and_resolve(&mut g, who, &WOLF, None);
    let wolf = g.s.battlefield()[0];
    resolve_all(&mut g);
    assert_eq!(g.s.object(wolf).face(), FaceIx::BACK);
    assert_eq!(life(&g), 20);
}

/// The rule [CR 702.145b]: "This permanent can't transform except due to its daybound ability."
///
/// [CR 702.145b]: https://yawgatog.com/resources/magic-rules/#R702145b
#[test]
fn an_instruction_to_transform_does_nothing() {
    let (mut g, wolf) = with_wolf(DayNight::Day, FaceIx::FRONT);
    let who = g.me;
    cast_and_resolve(&mut g, who, &MOONMIST, Some(wolf));
    resolve_all(&mut g);
    assert_eq!(g.s.object(wolf).face(), FaceIx::FRONT);
    assert_eq!(g.s.day_night(), DayNight::Day);
    assert_eq!(life(&g), 20);
}

/// A face-down permanent has no daybound, so it enters face down at night rather than
/// transformed. Turned face up, its front face has daybound at night, so it transforms at once
/// ([CR 702.145c]): "Any time a player controls a permanent that is front face up with
/// daybound and it's night, that player transforms that permanent."
///
/// [CR 702.145c]: https://yawgatog.com/resources/magic-rules/#R702145c
#[test]
fn a_face_down_daybound_card_turned_up_at_night_transforms() {
    let mut g = game();
    g.s.set_day_night(&g.t, DayNight::Night);
    let added = g.s.add_mana(g.me, None, ManaColor::White, 4).unwrap();
    g.x.events.push(added);
    let wolf = g.give(g.me, WOLF.name, Zone::Hand);
    g.pick(Opt::Cast {
        slot: wolf,
        face: FaceIx::DOWN,
        costs: crate::facade::card::Castings::NONE,
    });
    g.pass_both();
    let _ = g.decide();
    assert_eq!(g.s.object(wolf).zone(), Zone::Battlefield);
    assert_eq!(g.s.object(wolf).face(), FaceIx::DOWN);
    g.pick(Opt::TurnFaceUp(wolf));
    let _ = g.decide();
    assert_eq!(g.s.object(wolf).face(), FaceIx::BACK);
}

/// A phased-out permanent is treated as though it doesn't exist (see CR 702.26b), so it does
/// not transform as it becomes night. As it phases in at night, its front face has daybound,
/// and it transforms (CR 702.145c).
#[test]
fn a_phased_out_wolf_transforms_as_it_phases_in() {
    let (mut g, wolf) = with_wolf(DayNight::Day, FaceIx::FRONT);
    crate::facade::continuous::layers::refresh(&mut g.s, &g.t, &mut g.x.events).unwrap();
    g.s.phase_out(&g.t, g.s.permanents_in(Bitboard::single(wolf)))
        .unwrap();
    crate::facade::continuous::layers::refresh(&mut g.s, &g.t, &mut g.x.events).unwrap();
    let who = g.them;
    until_turn_of(&mut g, who);
    assert_eq!(g.s.day_night(), DayNight::Night);
    assert_eq!(g.s.object(wolf).face(), FaceIx::FRONT);
    let who = g.me;
    until_turn_of(&mut g, who);
    assert!(g.s.phased_out().is_empty());
    assert_eq!(g.s.object(wolf).face(), FaceIx::BACK);
}

/// A copy of the wolf on a single-faced card has daybound but can't transform (see CR
/// 701.27c: "If a spell or ability instructs a player to transform a permanent that isn't
/// represented by a transforming token or a transforming double-faced card, nothing
/// happens."), so as it becomes night only the wolf transforms.
#[test]
fn a_single_faced_copy_of_a_daybound_permanent_does_not_transform() {
    let (mut g, wolf) = with_wolf(DayNight::Day, FaceIx::FRONT);
    let clone = g.give(g.me, CLONE.name, Zone::Hand);
    g.pick(cast(clone));
    g.pass_both();
    g.pick(Opt::Object(wolf));
    resolve_all(&mut g);
    assert_eq!(g.s.copiable(clone).face(&g.t).name, "Test Daybound Wolf");
    // Casting the clone is one spell, so it stays day; the next turn has none.
    let who = g.them;
    until_turn_of(&mut g, who);
    let who = g.me;
    until_turn_of(&mut g, who);
    assert_eq!(g.s.day_night(), DayNight::Night);
    assert_eq!(g.s.object(wolf).face(), FaceIx::BACK);
    assert_eq!(g.s.object(clone).face(), FaceIx::FRONT);
}
