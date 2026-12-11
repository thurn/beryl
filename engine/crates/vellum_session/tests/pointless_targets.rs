//! A triggered ability that does nothing unless its controller pays mana as it resolves
//! ("you may pay {1}{C}. If you do, gain control of target creature") asks the human for no
//! target under the smart stops while they can't pay: the engine picks one, and the ability
//! resolves doing nothing. With the mana to pay, or under the exact stops, the target is asked.

use vellum_cards::CARDS;
use vellum_cards::names::{
    ELDRAZI_OBLIGATOR, GRIZZLY_BEARS, HAAZDA_SNARE_SQUAD, ISLAND, MOUNTAIN, PLAINS, STRIP_MINE,
};
use vellum_scenario::{P0, P1, Permanent, Scenario};
use vellum_search::Budget;
use vellum_session::protocol::{Candidate, Kind, ObjectId};
use vellum_session::{CandidateIndex, Game, Prepared, Seat, SessionId, Status, StopsSetting};

const SESSION: SessionId = SessionId(1);
const HUMAN: Seat = Seat::P0;
/// Enough of the human's decisions to cast or attack and see the trigger resolve.
const DECISIONS: usize = 12;

const BEARS: &[Permanent] = &[Permanent::new(GRIZZLY_BEARS), Permanent::new(GRIZZLY_BEARS)];

/// Eldrazi Obligator in hand, the two Bears it could take, and `lands` to cast it with.
const fn obligator(lands: &'static [&'static str]) -> Scenario {
    Scenario::new("obligator")
        .hand(P0, &[ELDRAZI_OBLIGATOR])
        .battlefield(P0, lands)
        .library(P0, &[ISLAND; 4])
        .permanents(P1, BEARS)
        .library(P1, &[ISLAND; 4])
}

/// Haazda Snare Squad ready to attack, the two Bears it could tap, and `lands`.
const fn snare_squad(lands: &'static [&'static str]) -> Scenario {
    Scenario::new("snare squad")
        .battlefield(P0, &[HAAZDA_SNARE_SQUAD])
        .battlefield(P0, lands)
        .library(P0, &[ISLAND; 4])
        .permanents(P1, BEARS)
        .library(P1, &[ISLAND; 4])
}

/// The kinds of decision the human is asked in `scenario` under `stops`, casting or attacking
/// with `card` when they can and otherwise taking the first candidate.
fn asked(scenario: &Scenario, card: &str, stops: StopsSetting) -> Vec<Kind> {
    let (table, state) = vellum_scenario::position(&CARDS, scenario).unwrap();
    let random = vellum_search::agent("random").unwrap();
    let mut game = Game::prepared(
        Prepared {
            agents: Prepared::across(HUMAN, (random.new)(&table, 1, Budget::DEFAULT)),
            stand_in: (random.new)(&table, 2, Budget::DEFAULT),
            scripted: false,
            hand_over: None,
            table,
            state,
            human: HUMAN,
            stops,
        },
        SESSION,
    );
    let mut asked = Vec::new();
    let mut acted = false;
    while let Some(view) = game.next_view() {
        let Status::Deciding { decision } = &view.status else {
            continue;
        };
        asked.push(decision.kind);
        if asked.len() == DECISIONS {
            break;
        }
        let named = |slot: ObjectId| {
            view.objects
                .iter()
                .any(|o| o.slot == slot && o.name.as_deref() == Some(card))
        };
        let pick = decision.candidates.iter().position(|c| match c.option {
            Candidate::Cast { slot, .. } | Candidate::Attack { slot } => !acted && named(slot),
            Candidate::Done => acted,
            _ => false,
        });
        acted |= pick.is_some();
        let checked = game.answer(decision.id, CandidateIndex(pick.unwrap_or(0) as u16));
        game.choose(checked.unwrap());
    }
    assert!(acted, "{card} was never cast or attacked with: {asked:?}");
    asked
}

const NO_COLORLESS: &[&str] = &[MOUNTAIN; 5];
const COLORLESS: &[&str] = &[MOUNTAIN, STRIP_MINE, STRIP_MINE, STRIP_MINE, STRIP_MINE];

#[test]
fn obligator_asks_no_target_it_cannot_pay_for() {
    let kinds = asked(&obligator(NO_COLORLESS), ELDRAZI_OBLIGATOR, StopsSetting::SMART);
    assert!(!kinds.contains(&Kind::Target), "{kinds:?}");
}

#[test]
fn obligator_asks_its_target_when_it_can_pay() {
    let kinds = asked(&obligator(COLORLESS), ELDRAZI_OBLIGATOR, StopsSetting::SMART);
    assert!(kinds.contains(&Kind::Target), "{kinds:?}");
}

#[test]
fn exact_stops_ask_an_unpayable_triggers_target() {
    let kinds = asked(&obligator(NO_COLORLESS), ELDRAZI_OBLIGATOR, StopsSetting::EXACT);
    assert!(kinds.contains(&Kind::Target), "{kinds:?}");
}

#[test]
fn snare_squad_asks_no_target_without_white_mana() {
    let kinds = asked(&snare_squad(&[ISLAND]), HAAZDA_SNARE_SQUAD, StopsSetting::SMART);
    assert!(!kinds.contains(&Kind::Target), "{kinds:?}");
}

#[test]
fn snare_squad_asks_its_target_with_white_mana() {
    let kinds = asked(&snare_squad(&[PLAINS]), HAAZDA_SNARE_SQUAD, StopsSetting::SMART);
    assert!(kinds.contains(&Kind::Target), "{kinds:?}");
}
