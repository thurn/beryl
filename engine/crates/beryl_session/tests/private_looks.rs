//! What each player is told of a look at the top of a library that only its player sees, and
//! of a question about one card of a hand. A library is a hidden zone
//! ([CR 400.2](https://yawgatog.com/resources/magic-rules/#R4002)): "Hidden zones are zones in
//! which not all players can be expected to see the cards' faces."

use beryl_cards::CARDS;
use beryl_engine::card::{Place, Purpose};
use beryl_engine::{Observation, Seat};
use beryl_scenario::Scenario;
use beryl_session::StopsSetting;
use beryl_session::protocol::{Moment, ObjectView, ZoneName, player_view};

/// The card scenario named `name`.
fn scenario(name: &str) -> &'static Scenario {
    (beryl_cards::scenarios().iter())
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
    beryl_scenario::visit(&CARDS, look, |t, s, d| {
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
    beryl_scenario::visit(&CARDS, kept, |_, _, d| {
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

/// While a player searches their opponent's graveyard, hand and library (Surgical Extraction),
/// the searcher's view names the opponent's library cards, and the opponent's view never names
/// any card in their own library.
#[test]
fn searching_an_opponents_zones_never_names_their_library_to_them() {
    let search = scenario("Surgical Extraction exiles the cards in all three zones");
    let mut seen = None;
    beryl_scenario::visit(&CARDS, search, |t, s, d| {
        if d.decider != Seat::P0 || d.prompt.purpose != Purpose::Search || seen.is_some() {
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
    let [searcher, searched] = seen.expect("Surgical Extraction's search");
    let searcher_sees_library = searcher
        .iter()
        .filter(|o| o.zone == ZoneName::Library && o.name.is_some())
        .count();
    assert!(
        searcher_sees_library >= 2,
        "the searcher sees the opponent's library: {searcher_sees_library}"
    );
    let opponent_sees_own_library: Vec<_> = searched
        .iter()
        .filter(|o| o.zone == ZoneName::Library && o.name.is_some())
        .collect();
    assert!(
        opponent_sees_own_library.is_empty(),
        "the searched player is never told cards in their own library: {opponent_sees_own_library:?}"
    );
}
