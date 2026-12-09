//! What each player is told of a look at the top of a library that only its player sees, and
//! of a question about one card of a hand. A library is a hidden zone
//! ([CR 400.2](https://yawgatog.com/resources/magic-rules/#R4002)): "Hidden zones are zones in
//! which not all players can be expected to see the cards' faces."

use vellum_cards::CARDS;
use vellum_engine::card::{Place, Purpose};
use vellum_engine::two_player::TwoPlayerSeat as _;
use vellum_engine::{Observation, Seat};
use vellum_scenario::Scenario;
use vellum_session::StopsSetting;
use vellum_session::protocol::{Moment, ObjectView, Side, ZoneName, player_view};

/// The card scenario named `name`.
fn scenario(name: &str) -> &'static Scenario {
    (vellum_cards::scenarios().iter())
        .flat_map(|&(_, scenarios)| scenarios.iter())
        .find(|scenario| scenario.name == name)
        .unwrap_or_else(|| panic!("no scenario {name:?}"))
}

/// While Narset's controller picks among the four cards she lets them look at, their view marks
/// those four private, and the opponent's view neither names them nor marks any card private.
#[test]
fn a_private_look_is_private_only_for_its_player() {
    let look = scenario("Narset's minus two takes a noncreature, nonland card");
    let mut seen = None;
    vellum_scenario::visit(&CARDS, look, |t, s, d| {
        if d.decider != Seat::P0 || d.prompt.purpose != Purpose::Look || seen.is_some() {
            return;
        }
        let view = |viewer| {
            let moment = Moment::Thinking {
                resolving: None,
                decision: None,
            };
            let obs = Observation::new(s, viewer);
            player_view(t, obs, moment, StopsSetting::SMART, &[]).objects
        };
        seen = Some([view(Seat::P0), view(Seat::P1)]);
    })
    .unwrap_or_else(|e| panic!("{e}"));
    let [mine, theirs] = seen.expect("Narset's look");
    let private = |objects: &[ObjectView]| -> Vec<ObjectView> {
        objects.iter().filter(|o| o.private).cloned().collect()
    };
    let looked = private(&mine);
    assert_eq!(looked.len(), 4, "the four cards looked at: {looked:?}");
    assert!(
        looked
            .iter()
            .all(|o| o.zone == ZoneName::Library && o.name.is_some())
    );
    assert!(private(&theirs).is_empty(), "{:?}", private(&theirs));
    let named_to_them: Vec<_> = (theirs.iter())
        .filter(|o| looked.iter().any(|l| l.slot == o.slot) && o.name.is_some())
        .collect();
    assert!(named_to_them.is_empty(), "{named_to_them:?}");
}

/// Sylvan Library asks about each chosen card on its own: the payment question is about that
/// one card, and its no puts it on top of its owner's library.
#[test]
fn sylvan_librarys_payment_is_about_one_card_put_on_top() {
    let kept = scenario("Sylvan Library: one card back, one kept for 4 life");
    let mut asked = Vec::new();
    vellum_scenario::visit(&CARDS, kept, |_, _, d| {
        if d.prompt.purpose == Purpose::UnlessPaysLife {
            asked.push((d.about.count(), d.prompt.places));
        }
    })
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        asked,
        vec![(1, [Place::None, Place::Top]); 2],
        "one question for each chosen card"
    );
}

/// Both seats' objects at the first time `searcher` is asked to pick from a search in the
/// card scenario named `name`: the searcher's first, then the other player's.
fn objects_at_first_search(name: &str, searcher: Seat) -> [Vec<ObjectView>; 2] {
    let mut seen = None;
    vellum_scenario::visit(&CARDS, scenario(name), |t, s, d| {
        if d.decider != searcher || d.prompt.purpose != Purpose::Search || seen.is_some() {
            return;
        }
        let view = |viewer| {
            let moment = Moment::Thinking {
                resolving: None,
                decision: None,
            };
            let obs = Observation::new(s, viewer);
            player_view(t, obs, moment, StopsSetting::SMART, &[]).objects
        };
        seen = Some([view(searcher), view(searcher.opponent())]);
    })
    .unwrap_or_else(|e| panic!("{e}"));
    seen.unwrap_or_else(|| panic!("no search in {name:?}"))
}

/// The cards of the library of the player on `side` that a view tells by name or printing.
fn library_told(objects: &[ObjectView], side: Side) -> Vec<&ObjectView> {
    (objects.iter())
        .filter(|o| o.zone == ZoneName::Library && o.owner == side)
        .filter(|o| o.name.is_some() || o.printing.is_some())
        .collect()
}

/// While a player searches their opponent's graveyard, hand and library (Surgical Extraction),
/// the searcher's view names the opponent's library cards, and the opponent's view never tells
/// them any card in their own library.
#[test]
fn searching_an_opponents_zones_never_names_their_library_to_them() {
    let [searcher, owner] = objects_at_first_search(
        "Surgical Extraction exiles the cards in all three zones",
        Seat::P0,
    );
    let seen = library_told(&searcher, Side::Opponent).len();
    assert!(
        seen >= 2,
        "the searcher sees the opponent's library: {seen}"
    );
    let told = library_told(&owner, Side::You);
    assert!(told.is_empty(), "the searched player is told: {told:?}");
}

/// While Doomsday's caster picks five cards from their library and graveyard, shown one zone
/// at a time, their view names their library, and the opponent's view tells them none of it.
#[test]
fn a_search_of_ones_own_library_and_graveyard_is_hidden_from_the_opponent() {
    let [caster, opponent] = objects_at_first_search(
        "Doomsday keeps five cards from library and graveyard and exiles the rest",
        Seat::P0,
    );
    let seen = library_told(&caster, Side::You).len();
    assert!(seen >= 5, "the caster sees their library: {seen}");
    let told = library_told(&opponent, Side::Opponent);
    assert!(told.is_empty(), "the opponent is told: {told:?}");
}
