//! Extra land plays (`Governed::ExtraLandPlays`), as Exploration's "You may play an additional
//! land on each of your turns." makes one, and triggers on a land being played
//! (`TriggerEvent::PlaysLand`), as City of Traitors' "When you play another land", with
//! test-only cards: how many lands are offered, the land plays the payment's lookahead keeps
//! mana for, the count of land plays left, and that a land put onto the battlefield is not
//! played.

use vellum_card::prelude::{
    Ability, CardDef, Cost, Face, Filter, Governed, LayerSpec, ManaCost, Modification, Objects,
    Players, RuleChange, Types, When, Zone as CardZone, card, gain_life, you,
};
use vellum_card::trigger::{Subject, Trigger, TriggerEvent};

use super::LAND;
use super::cast::{BEAR, DIVER, Game, ISLAND, PONDER, cast};
use super::chosen::{CAVERN, GOBLIN};
use super::paid_entry::VALE;
use crate::facade::bitboard::Bitboard;
use crate::facade::card::Purpose;
use crate::facade::castable_from_graveyard;
use crate::facade::ids::Seat;
use crate::facade::replacement::event::{self, Entry, Reason};
use crate::facade::state::{State, Zone};
use crate::facade::zone::Place;
use crate::facade::{CardTable, Choice, Decklist, Opt, Profile, Replay, apply, land_plays_left};
use vellum_kernel::format::Format;
use vellum_kernel::table::GameTable;

/// "You may play an additional land on each of your turns."
static EXPLORER: CardDef = card(
    "Test Explorer",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::ENCHANTMENT)
        .abilities(&[Ability::rule_change(&RuleChange {
            players: Players::You,
            what: Governed::ExtraLandPlays(1),
            when: When::AsUsual,
        })])],
);

/// A land with "When you play another land, you gain 1 life."
static TRAITOR: CardDef = card(
    "Test Traitor",
    &[Face::EMPTY
        .types(Types::LAND)
        .abilities(&[Ability::triggered(
            &Trigger::of(TriggerEvent::PlaysLand, Subject::Another(Filter::Any))
                .whose(Players::You),
        )
        .effect(&gain_life(you(), 1))])],
);

/// "You may play lands from your graveyard."
static CRUCIBLE: CardDef = card(
    "Test Crucible",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::CREATURE)
        .power_toughness(2, 4)
        .abilities(&[Ability::rule_change(&RuleChange {
            players: Players::You,
            what: Governed::PlayLandsFrom(CardZone::Graveyard),
            when: When::AsUsual,
        })])],
);

/// "All creatures lose all abilities."
static HUMBLE: CardDef = card(
    "Test Humble",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::ENCHANTMENT)
        .abilities(&[Ability::static_ability(&LayerSpec {
            affected: Objects::All {
                zone: CardZone::Battlefield,
                filter: Filter::Types(Types::CREATURE),
            },
            condition: None,
            modifications: &[Modification::LoseAllAbilities],
        })])],
);

/// A land with cycling {2} and a battlefield activated ability ("{T}: You gain 1 life.").
static CYCLING_LAND: CardDef = card(
    "Test Cycling Land",
    &[Face::EMPTY.types(Types::LAND).abilities(&[
        Ability::cycling(ManaCost::generic(2)),
        Ability::activated(Cost::TAP).effect(&gain_life(you(), 1)),
    ])],
);

static CARDS: CardTable = CardTable::new(&[
    &LAND,
    &ISLAND,
    &EXPLORER,
    &TRAITOR,
    &BEAR,
    &DIVER,
    &PONDER,
    &CRUCIBLE,
    &HUMBLE,
    &CYCLING_LAND,
    &VALE,
]);

const DECK: &Decklist = &[
    (20, "Test Land"),
    (10, "Test Island"),
    (2, "Test Explorer"),
    (2, "Test Traitor"),
    (2, "Test Bear"),
    (2, "Test Diver"),
    (2, "Test Ponder"),
    (2, "Test Crucible"),
    (2, "Test Humble"),
    (2, "Test Cycling Land"),
    (2, VALE.name),
];

fn game() -> Game {
    Game::with(&CARDS, DECK, Profile::EXACT)
}

/// Plays the land the open priority decision offers, if it offers one: identical cards in a
/// hand are offered as one.
fn play_a_land(g: &mut Game) -> bool {
    let d = g.current();
    let land =
        (0..d.len()).find_map(
            |i| match d.candidates.option(crate::facade::Choice(i as u16)) {
                Some(opt @ Opt::PlayLand(_)) => Some(opt),
                _ => None,
            },
        );
    land.is_some_and(|opt| {
        g.pick(opt);
        true
    })
}

/// How many more lands `player` may play this turn, read after the layers are current.
fn left(g: &mut Game, player: crate::facade::ids::Seat) -> u32 {
    g.current();
    land_plays_left(&g.s, &g.t, player)
}

#[test]
fn each_permanent_adds_a_land_play_and_the_count_resets_each_turn() {
    let mut g = game();
    let me = g.me;
    for _ in 0..5 {
        g.give(me, "Test Land", Zone::Hand);
    }
    g.give(me, "Test Explorer", Zone::Battlefield);
    assert!(play_a_land(&mut g) && play_a_land(&mut g));
    assert!(!play_a_land(&mut g), "one permanent allows two");

    g.give(me, "Test Explorer", Zone::Battlefield);
    assert!(play_a_land(&mut g));
    assert!(!play_a_land(&mut g), "two permanents allow three");
    assert_eq!(g.s.player(me).lands_played(), 3);

    g.s.begin_turn().unwrap();
    g.s.begin_turn().unwrap();
    g.main(me);
    assert_eq!(g.s.player(me).lands_played(), 0);
    assert!(play_a_land(&mut g) && play_a_land(&mut g));
    assert_eq!(g.s.player(me).lands_played(), 2);
}

#[test]
fn the_land_plays_left_count_the_extra_plays() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    g.give(me, "Test Land", Zone::Hand);
    assert_eq!(left(&mut g, me), 1);
    g.give(me, "Test Explorer", Zone::Battlefield);
    assert_eq!(left(&mut g, me), 2);
    // "You": the opponent's own land play is all they have.
    assert_eq!(left(&mut g, them), 1);
    assert!(play_a_land(&mut g));
    assert_eq!(left(&mut g, me), 1);
}

#[test]
fn playing_another_land_triggers_and_putting_one_onto_the_battlefield_does_not() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    g.give(me, "Test Explorer", Zone::Battlefield);
    g.give(me, "Test Explorer", Zone::Battlefield);
    // Its own play is not "another land".
    let traitor = g.give(me, "Test Traitor", Zone::Hand);
    g.pick(Opt::PlayLand(traitor));
    assert!(g.s.stack().is_empty());

    let land = g.give(me, "Test Land", Zone::Hand);
    g.pick(Opt::PlayLand(land));
    assert_eq!(g.s.stack().len(), 1, "the trigger");
    g.pass_both();
    assert_eq!(g.s.player(me).life(), 21);

    // A land an effect puts onto the battlefield was not played (CR 305.4).
    let put = g.give(me, "Test Land", Zone::Hand);
    event::move_batch(
        &mut g.s,
        &g.t,
        &mut g.x.events,
        Bitboard::single(put),
        Zone::Battlefield,
        Reason::Effect,
        Entry::default(),
    )
    .unwrap();
    assert_eq!(g.s.object(put).zone(), Zone::Battlefield);
    assert!(g.current().kind == crate::facade::DecisionKind::Priority && g.s.stack().is_empty());

    // "You": the opponent's land play doesn't trigger it.
    g.main(them);
    let theirs = g.give(them, "Test Land", Zone::Hand);
    g.pick(Opt::PlayLand(theirs));
    assert!(g.s.stack().is_empty());
    assert_eq!(g.s.player(me).life(), 21);
}

/// Casts a {1}{U} creature in `g.me`'s main phase with a Plains and two Islands, holding an
/// Island to play, a {1}{W} creature and a {U} sorcery, with one land played and `explorer`
/// on the battlefield, and says whether the Plains stayed untapped.
fn keeps_the_plains_with_a_land_played(explorer: bool) -> bool {
    let mut g = game();
    g.s.set_profile(Profile {
        taps_mana: Some(g.me),
        ..Profile::EXACT
    });
    let diver = g.give(g.me, "Test Diver", Zone::Hand);
    g.give(g.me, "Test Island", Zone::Hand);
    g.give(g.me, "Test Bear", Zone::Hand);
    g.give(g.me, "Test Ponder", Zone::Hand);
    let plains = g.give(g.me, "Test Land", Zone::Battlefield);
    g.give(g.me, "Test Island", Zone::Battlefield);
    g.give(g.me, "Test Island", Zone::Battlefield);
    if explorer {
        g.give(g.me, "Test Explorer", Zone::Battlefield);
    }
    g.s.board().set_lands_played(g.me, 1);
    g.pick(cast(diver));
    assert_eq!(g.s.object(diver).zone(), Zone::Stack);
    !g.s.object(plains).is_tapped()
}

#[test]
fn the_payment_lookahead_counts_the_extra_land_plays() {
    // With a land play left, the Plains and the Island to play cast the {1}{W} creature, so
    // the two Islands pay; with none, an Island is kept for the sorcery.
    assert!(keeps_the_plains_with_a_land_played(true));
    assert!(!keeps_the_plains_with_a_land_played(false));
}

/// All `Opt::PlayLand` slots offered by the open priority decision.
fn offered_lands(g: &mut Game) -> Vec<crate::facade::ids::Slot> {
    let d = g.current();
    (0..d.len())
        .filter_map(|i| match d.candidates.option(Choice(i as u16)) {
            Some(Opt::PlayLand(slot)) => Some(slot),
            _ => None,
        })
        .collect()
}

#[test]
fn graveyard_lands_may_be_played_and_stack_with_extra_land_plays() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    let gy_land1 = g.give(me, "Test Land", Zone::Graveyard);
    let gy_land2 = g.give(me, "Test Island", Zone::Graveyard);

    // Without permission, graveyard lands are neither offered nor marked playable.
    assert!(offered_lands(&mut g).is_empty());
    assert!(castable_from_graveyard(&g.s, &g.t, me).is_empty());

    g.give(me, "Test Crucible", Zone::Battlefield);
    let offered = offered_lands(&mut g);
    assert!(offered.contains(&gy_land1) && offered.contains(&gy_land2));
    let playable = castable_from_graveyard(&g.s, &g.t, me);
    assert!(playable.contains(gy_land1) && playable.contains(gy_land2));

    // Playing one land from the graveyard consumes the normal land play.
    g.pick(Opt::PlayLand(gy_land1));
    assert_eq!(g.s.object(gy_land1).zone(), Zone::Battlefield);
    assert_eq!(g.s.controller(gy_land1), me);
    assert_eq!(g.s.player(me).lands_played(), 1);
    assert!(offered_lands(&mut g).is_empty());

    // Stacking with `ExtraLandPlays` permits a second land play from the graveyard.
    g.give(me, "Test Explorer", Zone::Battlefield);
    assert_eq!(offered_lands(&mut g), vec![gy_land2]);
    g.pick(Opt::PlayLand(gy_land2));
    assert_eq!(g.s.object(gy_land2).zone(), Zone::Battlefield);
    assert_eq!(g.s.player(me).lands_played(), 2);

    // "You": the opponent does not gain permission on their turn.
    g.main(them);
    let opp_gy = g.give(them, "Test Land", Zone::Graveyard);
    assert!(offered_lands(&mut g).is_empty());
    assert!(!castable_from_graveyard(&g.s, &g.t, them).contains(opp_gy));
}

#[test]
fn graveyard_land_permission_ends_when_permanent_leaves_or_loses_abilities() {
    let mut g = game();
    let me = g.me;
    let gy_land = g.give(me, "Test Land", Zone::Graveyard);
    let crucible = g.give(me, "Test Crucible", Zone::Battlefield);
    assert_eq!(offered_lands(&mut g), vec![gy_land]);

    // Losing all abilities removes the static rule change.
    let humble = g.give(me, "Test Humble", Zone::Battlefield);
    assert!(offered_lands(&mut g).is_empty());
    assert!(castable_from_graveyard(&g.s, &g.t, me).is_empty());

    // Removing the ability-remover restores the permission.
    g.s.move_object(&mut g.x.events, humble, Zone::Graveyard, Place::Top)
        .unwrap();
    assert_eq!(offered_lands(&mut g), vec![gy_land]);

    // Moving the permanent off the battlefield ends the permission.
    g.s.move_object(&mut g.x.events, crucible, Zone::Graveyard, Place::Top)
        .unwrap();
    assert!(offered_lands(&mut g).is_empty());
    assert!(castable_from_graveyard(&g.s, &g.t, me).is_empty());
}

#[test]
fn graveyard_land_choices_collapse_duplicates_but_stay_distinct_from_hand() {
    let mut g = game();
    let me = g.me;
    g.give(me, "Test Crucible", Zone::Battlefield);
    let hand_land = g.give(me, "Test Land", Zone::Hand);
    let gy1 = g.give(me, "Test Land", Zone::Graveyard);
    let gy2 = g.give(me, "Test Land", Zone::Graveyard);

    let offered = offered_lands(&mut g);
    assert_eq!(
        offered.len(),
        2,
        "hand copy and one collapsed graveyard copy should be offered"
    );
    assert!(offered.contains(&hand_land));
    assert!(offered.contains(&gy1) ^ offered.contains(&gy2));
}

#[test]
fn graveyard_land_abilities_and_cycling_remain_unactivatable() {
    let mut g = game();
    let me = g.me;
    g.give(me, "Test Crucible", Zone::Battlefield);
    // Give plenty of mana sources so cycling {2} would be affordable if legal from graveyard.
    g.give(me, "Test Island", Zone::Battlefield);
    g.give(me, "Test Island", Zone::Battlefield);
    let cyc = g.give(me, "Test Cycling Land", Zone::Graveyard);

    let d = g.current();
    let mut saw_play = false;
    for i in 0..d.len() {
        match d.candidates.option(Choice(i as u16)) {
            Some(Opt::PlayLand(slot)) if slot == cyc => saw_play = true,
            Some(Opt::Activate { slot, .. }) if slot == cyc => {
                panic!("graveyard land activated ability or cycling must not be offered")
            }
            _ => {}
        }
    }
    assert!(
        saw_play,
        "graveyard land should still be playable as a land"
    );
}

#[test]
fn a_graveyard_land_that_cannot_enter_keeps_its_place_in_the_graveyard() {
    let mut g = game();
    let me = g.me;
    g.give(me, "Test Crucible", Zone::Battlefield);
    let vale = g.give(me, VALE.name, Zone::Graveyard);
    let top = g.give(me, LAND.name, Zone::Graveyard);
    let before = g.s.object_ref(vale);

    g.pick(Opt::PlayLand(vale));

    assert_eq!(g.s.object_ref(vale), before);
    assert_eq!(g.s.graveyard(me), &[vale, top]);
    assert_eq!(g.s.player(me).lands_played(), 1);
}

#[test]
fn shared_deck_graveyard_land_play_asks_and_enters_for_the_playing_seat() {
    static SHARED_CARDS: CardTable = CardTable::new(&[&CAVERN, &GOBLIN, &CRUCIBLE]);
    let deck: &Decklist = &[(20, CAVERN.name), (20, GOBLIN.name), (20, CRUCIBLE.name)];
    let t = GameTable::new(Format::SHARED_DECK, &SHARED_CARDS, [deck, &[]]).unwrap();
    let mut s: State = State::new(&t, 7, Profile::EXACT).unwrap();
    crate::begin(&t, &mut s);
    let mut x = crate::facade::Scratch::new();
    // Empty P1's hand so no identical hand copy collapses with or hides the graveyard check.
    for slot in
        crate::fixture_slots(s.zone(crate::facade::state::ZoneKey::Of(Seat::P1, Zone::Hand)))
    {
        s.move_object(&mut x.events, slot, Zone::Library, Place::Bottom)
            .unwrap();
    }
    // Find a land and a crucible in the shared library.
    let gy_land = s
        .library(Seat::P0)
        .iter()
        .copied()
        .find(|&slot| s.definition(slot).name(&t) == CAVERN.name)
        .expect("a land that chooses as it enters in the shared library");
    let crucible = s
        .library(Seat::P0)
        .iter()
        .copied()
        .find(|&slot| s.definition(slot).name(&t) == "Test Crucible")
        .expect("a Test Crucible in shared library");
    // Put the land into the shared graveyard (owner == None) and Crucible onto P1's battlefield.
    s.move_object(&mut x.events, gy_land, Zone::Graveyard, Place::Top)
        .unwrap();
    assert!(!s.has_owner(gy_land));
    event::move_one_by(
        &mut s,
        &t,
        &mut x.events,
        Seat::P1,
        crucible,
        Zone::Battlefield,
        Reason::Effect,
    )
    .unwrap();
    // Set P1's precombat main phase with priority.
    {
        let mut board = s.board();
        board.set_active(Seat::P1);
        board.set_step(crate::facade::TurnStep::PrecombatMain);
        board.set_priority(Seat::P1);
    }
    crate::facade::continuous::layers::refresh(&mut s, &t, &mut x.events).unwrap();

    let d = crate::facade::engine::decision(&s, &t, &mut x.events).unwrap();
    let ix = (0..d.len())
        .find(|&i| d.candidates.option(Choice(i as u16)) == Some(Opt::PlayLand(gy_land)))
        .expect("P1 should be offered the shared graveyard land");
    apply(&mut s, &t, &mut x, &mut Replay, Choice(ix as u16));
    let d = crate::facade::engine::decision(&s, &t, &mut x.events).unwrap();
    assert_eq!(
        (d.prompt.purpose, d.decider),
        (Purpose::CreatureType, Seat::P1)
    );
    assert_eq!(s.object(gy_land).zone(), Zone::Graveyard);
    assert_eq!(s.object(gy_land).owner(), None);
    apply(&mut s, &t, &mut x, &mut Replay, Choice(0));
    assert_eq!(s.object(gy_land).zone(), Zone::Battlefield);
    assert_eq!(s.object(gy_land).owner(), Some(Seat::P1));
    assert_eq!(s.controller(gy_land), Seat::P1);
}
