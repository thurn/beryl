//! Combo shortcuts: what the human is offered at their priority, and what a run does, saves
//! and takes back. One function per combo of `vellum_cards::COMBOS` plays it to its outcome.

use std::collections::BTreeMap;

use vellum_cards::names::{
    ACERERAK_THE_ARCHLICH, ALUREN, EXQUISITE_BLOOD, FOREST, GRIM_MONOLITH, HELIOD_SUN_CROWNED,
    ISLAND, KIKI_JIKI_MIRROR_BREAKER, MEMNITE, NATURALIZE, OMNISCIENCE, PESTERMITE, PLAINS,
    POWER_ARTIFACT, SANGUINE_BOND, SOUL_WARDEN, WALKING_BALLISTA,
};
use vellum_cards::{CARDS, COMBOS};
use vellum_engine::card::Purpose;
use vellum_engine::state::CounterKind;
use vellum_engine::{Seat, TurnStep};
use vellum_scenario::{P0, P1, Permanent, Scenario};
use vellum_search::{Budget, GameAgent};
use vellum_session::checkpoint::Checkpoint;
use vellum_session::protocol::{
    Candidate, ComboOffer, ComboRun, DecisionView, Kind, OutcomeView, Side, ZoneName,
};
use vellum_session::replay::Entry;
use vellum_session::{
    CandidateIndex, Game, PlayerView, Prepared, ReplayFile, SessionId, Status, StopsSetting,
};

use crate::play::{Casts, to_human};

const SESSION: SessionId = SessionId(1);

/// Acererak in the human's hand with `enabler` on their battlefield, and `library` cards in
/// their library, as their turn begins, against an opponent at 20 life.
fn acererak(enabler: &'static str, library: usize) -> Scenario {
    let lands: &'static [&'static str] = &[ISLAND; 40];
    let battlefield: &'static [&'static str] = Box::leak(Box::new([enabler]));
    Scenario::new("Acererak with a free-cast enabler")
        .at(3, P0, TurnStep::Upkeep)
        .battlefield(P0, battlefield)
        .hand(P0, &[ACERERAK_THE_ARCHLICH])
        .library(P0, &lands[..library])
        .library(P1, &[ISLAND; 5])
}

/// `scenario` as a recorded game rebuilt from its position, which a save replays, played to
/// the human's priority in their main phase, with the combos of `COMBOS` offered. The
/// opponent is the random agent, whose only candidate in these positions is to pass.
fn recorded(scenario: &Scenario) -> (Game, PlayerView) {
    recorded_until(scenario, |view| {
        let d = decision(view);
        !d.combos.is_empty()
            || d.candidates
                .iter()
                .any(|c| matches!(c.option, Candidate::Cast { .. }))
    })
}

/// [`recorded`], played on until `ready` holds of the human's view.
fn recorded_until(scenario: &Scenario, ready: impl Fn(&PlayerView) -> bool) -> (Game, PlayerView) {
    let (table, state) = vellum_scenario::position(&CARDS, scenario).unwrap();
    let decks = [Seat::P0, Seat::P1].map(|p| {
        let mut cards = BTreeMap::new();
        for c in table.deck::<vellum_engine::CardIx>(p) {
            *cards.entry(table.def(c).name.to_owned()).or_insert(0u8) += 1;
        }
        cards.into_iter().map(|(n, c)| (c, n)).collect()
    });
    let file = ReplayFile {
        format_version: vellum_session::replay::FORMAT_VERSION,
        legacy_waterbend: false,
        legacy_waterbend_mana: false,
        seed: 1,
        format: vellum_session::Format::CONSTRUCTED,
        decks: decks.into(),
        sideboards: Vec::new(),
        human: Some(0),
        agents: vec![(1, "random".to_owned())],
        // Exact stops stop the replay of the empty record at the upkeep, before the draw it
        // has no card for: the game plays live from there.
        stops: StopsSetting::EXACT,
        chooser: None,
        from: Some(Box::new(Checkpoint::of(&table, &state))),
        log: vec![],
        commit: None,
        stalls: Vec::new(),
    };
    let (mut game, mut view) =
        Game::from_replay_with_combos(&CARDS, &file, SESSION, Budget::DEFAULT, COMBOS).unwrap();
    view = to_human_or(&mut game, view);
    // On from the turn's beginning to the human's priority where the combo can be started.
    while !ready(&view) {
        game.choose(game.answer(decision(&view).id, CandidateIndex(0)).unwrap());
        view = to_human_or(&mut game, view);
    }
    (game, view)
}

/// `scenario`'s position played from the human's first decision, against `opponent`, with the
/// combos of `COMBOS` offered.
fn prepared(scenario: &Scenario, opponent: Box<dyn GameAgent + Send>) -> (Game, PlayerView) {
    let (table, state) = vellum_scenario::position(&CARDS, scenario).unwrap();
    let random = vellum_search::agent("random").unwrap();
    let mut game = Game::prepared(
        Prepared {
            agents: Prepared::across(Seat::P0, opponent),
            stand_in: (random.new)(&table, 2, Budget::DEFAULT),
            hand_over: None,
            scripted: false,
            table,
            state,
            human: Seat::P0,
            stops: StopsSetting::SMART,
        },
        SESSION,
    );
    game.keep_combos(COMBOS);
    let view = to_human(&mut game);
    (game, view)
}

/// The view to play on from: the latest the game drew, if it drew any.
fn to_human_or(game: &mut Game, before: PlayerView) -> PlayerView {
    let mut last = None;
    while let Some(view) = game.next_view() {
        last = Some(view);
    }
    last.unwrap_or(before)
}

fn decision(view: &PlayerView) -> &DecisionView {
    match &view.status {
        Status::Deciding { decision } => decision,
        status => panic!("no decision is open: {status:?}"),
    }
}

/// The offer of the Acererak combo in `view`, if it has one.
fn offer(view: &PlayerView) -> Option<&ComboOffer> {
    offer_of(view, ACERERAK_THE_ARCHLICH)
}

/// The offer in `view` of the combo that repeats `card`, if it has one.
fn offer_of<'a>(view: &'a PlayerView, card: &str) -> Option<&'a ComboOffer> {
    (decision(view).combos.iter()).find(|o| o.card == card)
}

/// Starts the offer of `view` and plays the run on to where the human decides again or the
/// game ends.
fn start(game: &mut Game, view: &PlayerView) -> PlayerView {
    let offer = offer(view).expect("the combo is offered").offer;
    game.combo(offer, 0).unwrap();
    to_human_or(game, view.clone())
}

fn life(view: &PlayerView, side: Side) -> i64 {
    view.players.at(side).life
}

fn combo_entries(game: &Game) -> Vec<&vellum_session::save::ComboEntry> {
    (game.replay().log.iter())
        .filter_map(|e| match e {
            Entry::Combo(run) => Some(run),
            _ => None,
        })
        .collect()
}

/// Acererak and Aluren drain the opponent from 20 life in one run, which the choice log
/// records as one entry, and a save of the game replays to the same end.
#[test]
fn acererak_with_aluren_is_offered_and_wins() {
    let (mut game, view) = recorded(&acererak(ALUREN, 30));
    assert_eq!(
        offer(&view).map(|o| o.outcome),
        Some(ComboRun::Win),
        "{:?}",
        decision(&view).combos
    );
    let logged = game.replay().log.len();
    let end = start(&mut game, &view);
    let Status::Over {
        outcome: OutcomeView::Win { winner, .. },
    } = end.status
    else {
        panic!("the run ends the game: {:?}", end.status);
    };
    assert_eq!(winner, Side::YOU);
    assert!(life(&end, Side::OPPONENT) <= 0);
    // The run is one entry, the rest of the log after it only what chance produced and the
    // opponent's answers in the first iteration.
    let runs = combo_entries(&game);
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].count, None);
    assert!(runs[0].ran >= 19, "{:?}", runs[0]);
    assert!(matches!(game.replay().log[logged], Entry::Combo(_)));
    let human_answers = game.replay().log[logged..]
        .iter()
        .filter(|e| matches!(e, Entry::Choice(c) if c.what.as_ref().is_some_and(|w| w.player == 0)))
        .count();
    assert_eq!(human_answers, 0);
    // The log names the run once.
    let loops = (end.events.iter())
        .filter(|e| matches!(e, vellum_session::protocol::GameEvent::Loop { .. }))
        .count();
    assert_eq!(loops, 1);

    // The save replays the run to the same end, and through a round trip of its file.
    let bytes = game.replay().to_bytes().unwrap();
    let file: ReplayFile =
        vellum_session::migrate::to_current(serde_json::from_slice(&bytes).unwrap(), &CARDS)
            .unwrap();
    let (again, reloaded) =
        Game::replay_exactly_with_combos(&CARDS, &file, SESSION, COMBOS).unwrap();
    assert_eq!(reloaded.status, end.status);
    assert_eq!(reloaded.players, end.players);
    assert_eq!(again.state_hash(), game.state_hash());
}

/// Omniscience casts Acererak for free as Aluren does, so the combo needs no named enabler.
#[test]
fn acererak_with_omniscience_is_offered() {
    let (_, view) = recorded(&acererak(OMNISCIENCE, 30));
    assert_eq!(offer(&view).map(|o| o.outcome), Some(ComboRun::Win));
}

/// With ten cards in the library, the Temple of Dumathoin draws run out before the drains
/// finish the opponent, so the trial run loses and nothing is offered.
#[test]
fn acererak_with_a_short_library_is_not_offered() {
    let (_, view) = recorded(&acererak(ALUREN, 10));
    assert_eq!(decision(&view).kind, Kind::Priority);
    assert_eq!(offer(&view), None);
}

/// An opponent who answers the first iteration with a spell of their own stops the run there,
/// and the human makes the rest of its decisions themselves. One Undo takes the whole run back
/// to the priority it began at, where the combo is offered again.
#[test]
fn an_opponent_who_acts_in_the_first_iteration_stops_the_run() {
    let scenario = acererak(ALUREN, 30)
        .battlefield(P1, &[FOREST, FOREST])
        .hand(P1, &[NATURALIZE]);
    let (mut game, view) = prepared(&scenario, Box::new(Casts));
    let before = game.state_hash();
    let stopped = start(&mut game, &view);
    let zone_of = |name: &str| {
        (stopped.objects.iter())
            .find(|o| o.name.as_deref() == Some(name))
            .map(|o| o.zone)
    };
    assert_eq!(zone_of(NATURALIZE), Some(ZoneName::Graveyard));
    assert_eq!(zone_of(ALUREN), Some(ZoneName::Graveyard));
    // The human answers the rest of the iteration under way themselves.
    assert_eq!(decision(&stopped).prompt.purpose, Purpose::Dungeon);
    assert!(offer(&stopped).is_none());
    let runs = combo_entries(&game);
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].ran, 0);

    let back = game.undo().unwrap();
    assert_eq!(game.state_hash(), before);
    let hand = (back.objects.iter())
        .filter(|o| o.zone == ZoneName::Hand && o.name.as_deref() == Some(ACERERAK_THE_ARCHLICH))
        .count();
    assert_eq!(hand, 1);
    assert!(offer(&back).is_some());
}

/// Grim Monolith untapped in the human's main phase, with Power Artifact cast onto it, played
/// to the human's priority after it resolves. The offer is made to the same game as a save of
/// it replays.
fn monolith_with_power_artifact() -> (Game, PlayerView) {
    let scenario = Scenario::new("Grim Monolith and Power Artifact")
        .at(3, P0, TurnStep::Upkeep)
        .battlefield(P0, &[GRIM_MONOLITH, ISLAND, ISLAND])
        .hand(P0, &[POWER_ARTIFACT])
        .library(P0, &[ISLAND; 5])
        .library(P1, &[ISLAND; 5]);
    let (mut game, mut view) = recorded(&scenario);
    let on_battlefield = |view: &PlayerView| {
        (view.objects.iter())
            .any(|o| o.name.as_deref() == Some(POWER_ARTIFACT) && o.zone == ZoneName::Battlefield)
    };
    let mut steps = 0;
    while !on_battlefield(&view) {
        steps += 1;
        assert!(steps < 20, "Power Artifact never resolves");
        let d = decision(&view);
        let cast = (d.candidates.iter())
            .position(|c| matches!(c.option, Candidate::Cast { .. }))
            .filter(|_| d.kind == Kind::Priority && view.stack.is_empty());
        let index = cast.unwrap_or_else(|| {
            // Pass priority to resolve the spell, or answer its prompts with the first candidate.
            if d.kind == Kind::Priority {
                (d.candidates.iter())
                    .position(|c| matches!(c.option, Candidate::Pass))
                    .unwrap_or(0)
            } else {
                0
            }
        });
        let answer = game
            .answer(decision(&view).id, CandidateIndex(index as u16))
            .unwrap();
        game.choose(answer);
        view = to_human_or(&mut game, view);
    }
    (game, view)
}

/// With Power Artifact on it, Grim Monolith taps for {C}{C}{C} and untaps for {2}, a net {C}
/// each time around, which the run repeats as often as the player asks.
#[test]
fn grim_monolith_with_power_artifact_nets_one_mana_each_time() {
    let (mut game, view) = monolith_with_power_artifact();
    let found = offer_of(&view, GRIM_MONOLITH)
        .unwrap_or_else(|| panic!("the combo is offered: {:#?}", decision(&view).candidates));
    assert_eq!(
        found.outcome,
        ComboRun::Times {
            default: 100,
            max: 1_000_000
        }
    );
    let pool = |v: &PlayerView| v.players.at(Side::YOU).mana.colorless;
    let before = pool(&view);
    game.combo(found.offer, 10).unwrap();
    let end = to_human_or(&mut game, view.clone());
    // Ten iterations leave the pool 10 larger, and the hand holds priority: the 11 colorless
    // mana is the ten the run netted and the one the last tap left over.
    assert_eq!(
        pool(&end) - before,
        10,
        "{:?}",
        end.players.at(Side::YOU).mana
    );
    assert!(matches!(end.status, Status::Deciding { .. }));
    let runs = combo_entries(&game);
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].count, Some(10));
    assert_eq!(runs[0].ran, 10);

    let bytes = game.replay().to_bytes().unwrap();
    let file: ReplayFile =
        vellum_session::migrate::to_current(serde_json::from_slice(&bytes).unwrap(), &CARDS)
            .unwrap();
    let (again, reloaded) =
        Game::replay_exactly_with_combos(&CARDS, &file, SESSION, COMBOS).unwrap();
    assert_eq!(reloaded.players, end.players);
    assert_eq!(again.state_hash(), game.state_hash());
}

/// Three hundred iterations pass the 255 that `Small`'s `u8` mana pool holds, so the game
/// switches to `Large` partway and still ends with every iteration's mana in the pool.
#[test]
fn grim_monolith_with_power_artifact_outgrows_a_small_pool() {
    let (mut game, view) = monolith_with_power_artifact();
    let offer = offer_of(&view, GRIM_MONOLITH)
        .expect("the combo is offered")
        .offer;
    let before = view.players.at(Side::YOU).mana.colorless;
    game.combo(offer, 300).unwrap();
    let end = to_human_or(&mut game, view);
    assert_eq!(end.players.at(Side::YOU).mana.colorless - before, 300);
    assert_eq!(combo_entries(&game)[0].ran, 300);
}

/// A version 17 save reads unchanged but for its version: no older file has a combo's run.
#[test]
fn a_version_17_save_reads_as_version_18() {
    let v17 = serde_json::json!({ "formatVersion": 17, "seed": 1, "log": ["halt"] });
    let chain = &vellum_session::migrate::CHAIN;
    let v18 = vellum_session::migrate::upgrade(v17.clone(), &CARDS, &chain[..17]).unwrap();
    let mut expected = v17;
    expected["formatVersion"] = 18.into();
    assert_eq!(v18, expected);
}

/// Kiki-Jiki and Pestermite offer a run of a chosen count: five iterations leave Kiki-Jiki
/// untapped and the original Pestermite with five hasty tokens, and a save replays the run to
/// the same state.
#[test]
fn kiki_jiki_and_pestermite_make_the_chosen_number_of_copies() {
    let scenario = Scenario::new("Kiki-Jiki copies Pestermite")
        .at(3, P0, TurnStep::Upkeep)
        .battlefield(P0, &[KIKI_JIKI_MIRROR_BREAKER, PESTERMITE])
        // The pieces are also in the library so that they are in the decklist, which keeps
        // the combo for the game.
        .library(
            P0,
            &[KIKI_JIKI_MIRROR_BREAKER, PESTERMITE, ISLAND, ISLAND, ISLAND],
        )
        .library(P1, &[ISLAND; 5]);
    let (mut game, view) = recorded(&scenario);
    let found = (decision(&view).combos.iter())
        .find(|o| o.card == KIKI_JIKI_MIRROR_BREAKER)
        .expect("the combo is offered");
    assert_eq!(
        found.outcome,
        ComboRun::Times {
            default: 1000,
            max: 1_000_000
        }
    );
    game.combo(found.offer, 5).unwrap();
    let end = to_human_or(&mut game, view);
    let named = |name: &str| {
        (end.objects.iter())
            .filter(|o| o.zone == ZoneName::Battlefield && o.name.as_deref() == Some(name))
            .collect::<Vec<_>>()
    };
    let kiki = named(KIKI_JIKI_MIRROR_BREAKER);
    assert_eq!(kiki.len(), 1);
    assert!(!kiki[0].tapped);
    let mites = named(PESTERMITE);
    assert_eq!(mites.len(), 6);
    assert_eq!(mites.iter().filter(|o| !o.summoning_sick).count(), 6);
    assert_eq!(combo_entries(&game).len(), 1);

    let bytes = game.replay().to_bytes().unwrap();
    let file: ReplayFile =
        vellum_session::migrate::to_current(serde_json::from_slice(&bytes).unwrap(), &CARDS)
            .unwrap();
    let (again, reloaded) =
        Game::replay_exactly_with_combos(&CARDS, &file, SESSION, COMBOS).unwrap();
    assert_eq!(reloaded.players, end.players);
    assert_eq!(again.state_hash(), game.state_hash());
}

/// The human controls Exquisite Blood, Sanguine Bond and Soul Warden, with Memnite in hand,
/// against an opponent at 20 life.
fn blood_and_bond() -> Scenario {
    Scenario::new("Exquisite Blood and Sanguine Bond")
        .at(3, P0, TurnStep::Upkeep)
        .battlefield(P0, &[EXQUISITE_BLOOD, SANGUINE_BOND, SOUL_WARDEN])
        .hand(P0, &[MEMNITE])
        .library(P0, &[ISLAND; 5])
        .library(P1, &[ISLAND; 5])
}

/// Passes the human's priority once and plays on to their next decision.
fn pass_once(game: &mut Game, view: &PlayerView) -> PlayerView {
    let pass = (decision(view).candidates.iter())
        .position(|c| matches!(c.option, Candidate::Pass))
        .expect("the human may pass");
    game.choose(
        game.answer(decision(view).id, CandidateIndex(pass as u16))
            .unwrap(),
    );
    to_human_or(game, view.clone())
}

/// With nothing on the stack, passing only changes the step, so the combo is not offered.
/// Once the human gains 1 life, with Sanguine Bond's trigger on the stack, it is offered, wins
/// the game, and a save of the game replays to the same end.
#[test]
fn exquisite_blood_with_sanguine_bond_is_offered_on_a_life_gain_and_wins() {
    let (mut game, view) = recorded(&blood_and_bond());
    assert_eq!(decision(&view).kind, Kind::Priority);
    assert!(view.stack.is_empty());
    assert_eq!(offer_of(&view, EXQUISITE_BLOOD), None);

    // Memnite enters, and Soul Warden's trigger gains the human 1 life, triggering the Bond.
    let cast = (decision(&view).candidates.iter())
        .position(|c| matches!(c.option, Candidate::Cast { .. }))
        .expect("Memnite is castable");
    game.choose(
        game.answer(decision(&view).id, CandidateIndex(cast as u16))
            .unwrap(),
    );
    let mut view = to_human_or(&mut game, view);
    while life(&view, Side::YOU) <= 20 {
        view = pass_once(&mut game, &view);
    }
    assert_eq!(life(&view, Side::YOU), 21);
    assert!(!view.stack.is_empty());
    assert_eq!(
        offer_of(&view, EXQUISITE_BLOOD).map(|o| o.outcome),
        Some(ComboRun::Win)
    );

    let offer = offer_of(&view, EXQUISITE_BLOOD).unwrap().offer;
    game.combo(offer, 0).unwrap();
    let end = to_human_or(&mut game, view);
    let Status::Over {
        outcome: OutcomeView::Win { winner, .. },
    } = end.status
    else {
        panic!("the run ends the game: {:?}", end.status);
    };
    assert_eq!(winner, Side::YOU);
    assert!(life(&end, Side::OPPONENT) <= 0);

    let bytes = game.replay().to_bytes().unwrap();
    let file: ReplayFile =
        vellum_session::migrate::to_current(serde_json::from_slice(&bytes).unwrap(), &CARDS)
            .unwrap();
    let (again, reloaded) =
        Game::replay_exactly_with_combos(&CARDS, &file, SESSION, COMBOS).unwrap();
    assert_eq!(reloaded.status, end.status);
    assert_eq!(reloaded.players, end.players);
    assert_eq!(again.state_hash(), game.state_hash());
}

/// Heliod and a Walking Ballista with `counters` counters, and two Plains for Heliod's
/// ability, at the human's first main phase, against an opponent at 20 life.
fn ballista(counters: u8) -> Scenario {
    let permanents: &'static [Permanent] = Box::leak(Box::new([
        Permanent::new(HELIOD_SUN_CROWNED),
        Permanent::new(WALKING_BALLISTA).counters(CounterKind::PlusOne, counters),
        Permanent::new(PLAINS),
        Permanent::new(PLAINS),
    ]));
    Scenario::new("Heliod and Walking Ballista")
        .at(3, P0, TurnStep::Upkeep)
        .permanents(P0, permanents)
        // A combo's pieces must be in a decklist, which the battlefield alone does not put them
        // in.
        .library(
            P0,
            &[HELIOD_SUN_CROWNED, WALKING_BALLISTA, ISLAND, ISLAND, ISLAND],
        )
        .library(P1, &[ISLAND; 5])
}

/// Answers the human's open decision with the first candidate that `wanted` accepts.
fn answer_with(
    game: &mut Game,
    view: PlayerView,
    wanted: impl Fn(&Candidate) -> bool,
) -> PlayerView {
    let d = decision(&view);
    let index = (d.candidates.iter())
        .position(|c| wanted(&c.option))
        .unwrap_or_else(|| panic!("no such candidate among {:?}", d.candidates));
    game.choose(game.answer(d.id, CandidateIndex(index as u16)).unwrap());
    to_human_or(game, view)
}

/// Gives Ballista lifelink by hand with Heliod's `{1}{W}` ability, as a player would: the
/// ability, the target, then passing until it resolves.
fn give_lifelink(game: &mut Game, mut view: PlayerView) -> PlayerView {
    let slot_of = |view: &PlayerView, name: &str| {
        (view.objects.iter())
            .find(|o| o.name.as_deref() == Some(name) && o.zone == ZoneName::Battlefield)
            .map(|o| o.slot)
            .unwrap()
    };
    let heliod = slot_of(&view, HELIOD_SUN_CROWNED);
    let ballista = slot_of(&view, WALKING_BALLISTA);
    view = answer_with(
        game,
        view,
        |c| matches!(c, Candidate::Activate { slot, ability: 2, .. } if *slot == heliod),
    );
    // Anything the activation asks on the way: its target, then its payment.
    while decision(&view).kind != Kind::Priority
        || decision(&view).prompt.purpose != Purpose::Priority
    {
        view = answer_with(game, view, |c| {
            matches!(c, Candidate::Object { slot } if *slot == ballista)
                || !matches!(c, Candidate::Object { .. })
        });
    }
    // Pass until the ability resolves and the human has priority with an empty stack.
    while !view.stack.is_empty() {
        view = answer_with(game, view, |c| matches!(c, Candidate::Pass));
    }
    view
}

/// With lifelink on Ballista, which holds two counters (one counter would die as the cost of
/// the first ping, with nothing left for Heliod's trigger to target), the combo is offered and drains the
/// opponent from 20 life, and a save of the game replays the run to the same end.
#[test]
fn heliod_and_ballista_with_lifelink_is_offered_and_wins() {
    let (mut game, view) = recorded_until(&ballista(2), main_priority);
    let view = give_lifelink(&mut game, view);
    let offered = offer_of(&view, WALKING_BALLISTA).map(|o| o.outcome);
    assert_eq!(offered, Some(ComboRun::Win), "{:?}", decision(&view).combos);
    let offer = offer_of(&view, WALKING_BALLISTA).unwrap().offer;
    game.combo(offer, 0).unwrap();
    let end = to_human_or(&mut game, view);
    let Status::Over {
        outcome: OutcomeView::Win { winner, .. },
    } = end.status
    else {
        panic!("the run ends the game: {:?}", end.status);
    };
    assert_eq!(winner, Side::YOU);
    assert!(life(&end, Side::OPPONENT) <= 0);

    let bytes = game.replay().to_bytes().unwrap();
    let file: ReplayFile =
        vellum_session::migrate::to_current(serde_json::from_slice(&bytes).unwrap(), &CARDS)
            .unwrap();
    let (again, reloaded) =
        Game::replay_exactly_with_combos(&CARDS, &file, SESSION, COMBOS).unwrap();
    assert_eq!(reloaded.status, end.status);
    assert_eq!(again.state_hash(), game.state_hash());
}

/// Before Ballista has lifelink the pings gain no life, so the trial run does not win and
/// nothing is offered.
#[test]
fn heliod_and_ballista_without_lifelink_is_not_offered() {
    let (_, view) = recorded_until(&ballista(2), main_priority);
    assert_eq!(decision(&view).kind, Kind::Priority);
    assert_eq!(offer_of(&view, WALKING_BALLISTA), None);
}

/// The human's priority in their first main phase, with something on the board to use.
fn main_priority(view: &PlayerView) -> bool {
    matches!(view.status, Status::Deciding { .. })
        && decision(view).kind == Kind::Priority
        && (decision(view).candidates.iter())
            .any(|c| matches!(c.option, Candidate::Activate { .. }))
}
