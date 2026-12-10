//! The generated names, the card table and the decklists.

use vellum_engine::PlayerSet;
use vellum_engine::card::{
    AbilityKind, CostAction, FaceIx, ManaColor, Purpose, Subtype, Supertypes, Types,
};
use vellum_engine::rng::SplitMix64;
use vellum_engine::state::LinkKind;

use vellum_engine::{
    Choice, Decision, DecisionKind, Format, GameTable, Observation, Opt, Outcome, Profile, Replay,
    Scratch, Seat, State, Step, TurnStep, Zone, ZoneKey, apply, next,
};

use crate::{CARDS, decks, names};

mod breach_loop;
mod companion;
mod copies;
mod derive;
mod equipment;
mod facts;
pub(crate) mod fixtures;
mod knowledge;
mod props;
mod render;
mod slot_order;

mod store;
mod text;
mod vocabulary;

/// The generated tables: one card and one list of scenarios per card file, under the card's
/// own name, and a constant for every card.
#[test]
fn the_registry_lists_every_card_file_once() {
    let mut seen = std::collections::BTreeSet::new();
    assert_eq!(CARDS.cards().len(), crate::scenarios().len());
    for (def, (name, _)) in CARDS.cards().iter().zip(crate::scenarios()) {
        assert_eq!(def.name, *name);
        assert!(seen.insert(def.name), "{name} is listed twice");
    }
    assert!(seen.len() >= 47, "a card file is gone: {seen:?}");
    assert_eq!(
        names::JACE_WIELDER_OF_MYSTERIES,
        "Jace, Wielder of Mysteries"
    );
    assert_eq!(names::FOREST, "Forest");
}

/// A decklist file's main deck: its `<count> <name>` lines up to the blank line before the
/// sideboard.
fn main_deck(path: &str) -> List {
    decklist(path).0
}

/// A decklist's `<count> <name>` entries, as owned strings.
type List = Vec<(u8, String)>;

/// A decklist file's main deck and sideboard: the `<count> <name>` lines before the first
/// blank line, and those after it.
fn decklist(path: &str) -> (List, List) {
    let text = vellum_test_files::read_to_string(path).unwrap();
    let parse = |line: &str| {
        let (count, name) = line.split_once(' ').expect("a <count> <name> line");
        (count.parse().unwrap(), name.trim().to_string())
    };
    let mut lines = text.lines();
    let main = lines
        .by_ref()
        .take_while(|line| !line.trim().is_empty())
        .map(parse)
        .collect();
    let sideboard = lines
        .filter(|line| !line.trim().is_empty())
        .map(parse)
        .collect();
    (main, sideboard)
}

/// Each deck of `TEST_DECKS` matches its `docs/sample-decks/<key>.txt` file, main deck and
/// sideboard, in the file's order.
#[test]
fn the_test_decks_match_their_decklist_files() {
    for &key in decks::TEST_DECKS {
        let path = format!("docs/sample-decks/{key}.txt");
        let deck = decks::named(key).unwrap();
        let (main, sideboard) = decklist(&path);
        assert_eq!(decks::owned(deck.list), main, "{path}");
        assert_eq!(decks::owned(deck.sideboard), sideboard, "{path}");
    }
}

#[test]
fn the_decks_are_forty_cards_matching_their_decklist_files() {
    for (deck, path, names) in [
        (
            decks::WU_CONTROL,
            "docs/sample-decks/2025-11-18-17lands-cb8d5d5f-wu-control.txt",
            30,
        ),
        (
            decks::VINTAGE_WU_CONTROL,
            "docs/sample-decks/2026-10-17-PrinceJools-wu-control.txt",
            29,
        ),
    ] {
        assert_eq!(deck.len(), names, "{path}");
        let total: u32 = deck.iter().map(|&(n, _)| u32::from(n)).sum();
        assert_eq!(total, 40, "{path}");
        let mut ours: Vec<(u8, String)> = deck.iter().map(|&(n, c)| (n, c.to_string())).collect();
        let mut theirs = main_deck(path);
        ours.sort_unstable_by(|a, b| a.1.cmp(&b.1));
        theirs.sort_unstable_by(|a, b| a.1.cmp(&b.1));
        assert_eq!(ours, theirs, "{path}");
    }
}

#[test]
fn named_jeskai_control_builds_a_constructed_mirror() {
    let deck = vellum_card_names::decks::named("legacy-jeskai-control").unwrap();
    assert!(!deck.shared);
    assert_eq!(deck.list, decks::LEGACY_JESKAI_CONTROL);
    assert_eq!(deck.sideboard, decks::LEGACY_JESKAI_CONTROL_SIDEBOARD);
    GameTable::with_sideboards(
        Format::CONSTRUCTED,
        &CARDS,
        [deck.list; 2],
        [deck.sideboard; 2],
    )
    .unwrap();
}

#[test]
fn named_deadguy_ale_builds_a_constructed_mirror() {
    let deck = vellum_card_names::decks::named("legacy-deadguy-ale").unwrap();
    assert!(!deck.shared);
    assert_eq!(deck.list, decks::DEADGUY_ALE);
    assert_eq!(deck.sideboard, decks::DEADGUY_ALE_SIDEBOARD);
    GameTable::with_sideboards(
        Format::CONSTRUCTED,
        &CARDS,
        [deck.list; 2],
        [deck.sideboard; 2],
    )
    .unwrap();
}

#[test]
fn every_card_file_is_in_the_table_under_its_own_name() {
    let mut names: Vec<_> = CARDS.cards().iter().map(|c| c.name).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), CARDS.cards().len());
    for card in CARDS.cards() {
        assert!(std::ptr::eq(CARDS.get(card.name).unwrap(), *card));
    }
}

/// The definition check, for the cards whose files write `CardDef` literals: one built with
/// `vellum_card::card` was checked as it compiled.
#[test]
fn every_card_and_token_is_well_formed() {
    for &card in CARDS.cards() {
        for def in std::iter::once(card).chain(card.tokens.iter().copied()) {
            assert_eq!(def.check(), Ok(()), "{}", def.name);
        }
    }
}

#[test]
fn tundra_is_a_plains_island_with_both_mana_abilities() {
    let tundra = CARDS.get(names::TUNDRA).unwrap().front();
    assert_eq!(tundra.types, Types::LAND);
    assert!(!tundra.supertypes.contains(Supertypes::BASIC));
    assert!(
        tundra
            .subtypes
            .read(&vellum_card::Words::NONE)
            .contains(Subtype::Plains)
    );
    assert!(
        tundra
            .subtypes
            .read(&vellum_card::Words::NONE)
            .contains(Subtype::Island)
    );
    let produced: Vec<_> = tundra
        .abilities
        .iter()
        .map(|a| {
            assert_eq!(a.kind(), AbilityKind::Mana);
            assert!(a.cost().does(CostAction::Tap));
            (
                a.produces().includes(ManaColor::White),
                a.produces().includes(ManaColor::Blue),
            )
        })
        .collect();
    assert_eq!(produced, [(true, false), (false, true)]);
    for (name, color) in [
        (names::PLAINS, ManaColor::White),
        (names::ISLAND, ManaColor::Blue),
    ] {
        let basic = CARDS.get(name).unwrap().front();
        assert!(basic.supertypes.contains(Supertypes::BASIC));
        assert_eq!(basic.abilities.len(), 1);
        assert!(basic.abilities[0].produces().includes(color));
    }
}

#[test]
fn a_game_of_the_three_lands_runs_to_decking() {
    let deck = &[
        (14, names::PLAINS),
        (13, names::ISLAND),
        (13, names::TUNDRA),
    ];
    let t = GameTable::new(Format::CONSTRUCTED, &CARDS, [deck, deck]).unwrap();
    let mut s = State::new(&t, 42, Profile::SMART).unwrap();
    let mut x = Scratch::new();
    let choose = |d: &Decision| match d.kind {
        DecisionKind::Priority => Choice((d.len() - 1) as u16),
        _ => Choice(0),
    };
    let outcome = loop {
        match next(&mut s, &t, &mut x, &mut Replay) {
            Step::Over(outcome) => break outcome,
            Step::Decide(d) => apply(&mut s, &t, &mut x, &mut Replay, choose(&d)),
        }
    };
    assert_eq!(outcome, Outcome::Win(s.turn().starting_player()));
    assert_eq!(s.battlefield().len(), 67);
}

/// Every card's scenarios pass, under each numbering of the decks' slots, and play out the
/// same under each. Written, rules-library and generated scenarios also compare the state
/// and decisions in both layouts. Debug builds check the engine's invariants at every position.
#[test]
fn every_card_has_scenarios_and_they_pass() {
    let mut cards: Vec<_> = crate::scenarios().iter().map(|&(name, _)| name).collect();
    cards.sort_unstable();
    let mut table: Vec<_> = CARDS.cards().iter().map(|c| c.name).collect();
    table.sort_unstable();
    assert_eq!(cards, table, "one SCENARIOS entry per card");
    let mut failures = Vec::new();
    // A card's own, then the rules library's entries' (`crate::library`).
    for (card, scenarios) in crate::scenarios()
        .iter()
        .copied()
        .chain(crate::library::by_card())
    {
        for scenario in scenarios {
            failures.extend(plays_alike_in_every_slot_order(card, scenario));
            failures.extend(layout_failure(card, scenario));
        }
    }
    // The derive tests replay generated scenarios under every slot order. Here they
    // also compare layouts and demonstrate every mutation for cards without written scenarios.
    let generated: std::collections::BTreeMap<_, _> =
        crate::derive::all().iter().copied().collect();
    for (&card, &scenarios) in &generated {
        for scenario in scenarios {
            failures.extend(layout_failure(card, scenario));
        }
    }
    let mut blind = Vec::new();
    for (&def, &(_, written)) in CARDS.cards().iter().zip(crate::scenarios()) {
        if !written.is_empty() {
            continue;
        }
        let has_library = crate::library::by_card()
            .any(|(card, scenarios)| card == def.name && !scenarios.is_empty());
        let cases = generated.get(def.name).copied().unwrap_or_default();
        if cases.is_empty() {
            if !has_library {
                failures.push(format!("{} has no scenario", def.name));
            }
            continue;
        }
        let report = crate::mutation::generated(def, cases);
        if !has_library {
            for survivor in report.survivors {
                failures.push(format!("{}: generated scenarios miss {survivor}", def.name));
            }
        }
        blind.extend(report.blind.into_iter().map(|mutant| (def.name, mutant)));
    }
    for &(card, mutant, _) in crate::mutation::ORACLE_BLIND {
        if !blind.iter().any(|(c, m)| *c == card && m == mutant) {
            failures.push(format!(
                "{card}: {mutant} is no longer oracle-blind, so drop it from `ORACLE_BLIND`"
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Reports layout failures alongside the other scenarios, even if an engine invariant panics.
fn layout_failure(card: &str, scenario: &vellum_scenario::Scenario) -> Option<String> {
    use std::panic::{AssertUnwindSafe, catch_unwind};

    match catch_unwind(AssertUnwindSafe(|| {
        vellum_scenario::plays_alike_in_both_layouts(&CARDS, scenario)
    })) {
        Ok(Ok(())) => None,
        Ok(Err(error)) => Some(format!("{card} (both layouts): {error}")),
        Err(_) => Some(format!("{card} (both layouts): {} panicked", scenario.name)),
    }
}

/// Why `scenario` of `card` fails in the strict runner under some slot order, or plays out
/// otherwise under one than under the dealt slots, if it does
/// (`every_card_has_scenarios_and_they_pass`).
pub(crate) fn plays_alike_in_every_slot_order(
    card: &str,
    scenario: &vellum_scenario::Scenario,
) -> Option<String> {
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use vellum_scenario::Slots;

    let mut dealt = None;
    for slots in Slots::ALL {
        // An invariant violation panics; report it with the rest.
        let run = catch_unwind(AssertUnwindSafe(|| {
            vellum_scenario::trace_with(&CARDS, scenario, slots)
        }));
        let positions = match run {
            Ok(Ok(positions)) => format!("{positions:?}"),
            Ok(Err(e)) => return Some(format!("{card} ({slots:?} slots): {e}")),
            Err(_) => {
                let name = scenario.name;
                return Some(format!("{card} ({slots:?} slots): {name} panicked"));
            }
        };
        match &dealt {
            None => dealt = Some(positions),
            Some(d) if *d != positions => {
                return Some(format!(
                    "{card} ({slots:?} slots): {} plays out otherwise than with the dealt slots",
                    scenario.name
                ));
            }
            Some(_) => {}
        }
    }
    None
}

/// The lands one effect untaps untap together
/// ([CR 701.26b](https://yawgatog.com/resources/magic-rules/#R70126b)): "To untap a permanent,
/// rotate it back to the upright position from a sideways position." Their untap events, which
/// the UI animates and a "becomes untapped" trigger would follow, come in the order the lands
/// entered the battlefield, whatever slots their cards are in and whichever was chosen first.
/// The lands differ so that the events tell them apart, which positions never do.
#[test]
fn lands_untapped_by_one_effect_untap_in_battlefield_order() {
    use vellum_engine::event::Event;
    use vellum_scenario::{Action, Assertion, P0, P1, Permanent, Scenario, Slots};

    const TEFERI: &str = names::TEFERI_HERO_OF_DOMINARIA;
    const LANDS: [&str; 2] = [names::PLAINS, names::ISLAND];
    const UNTAP: Scenario = Scenario::new("one effect untaps a Plains and an Island")
        .permanents(
            P0,
            &[
                Permanent::new(TEFERI),
                Permanent::new(LANDS[0]).tapped(),
                Permanent::new(LANDS[1]).tapped(),
            ],
        )
        .library(P0, &[names::ISLAND])
        .library(P1, &[names::ISLAND])
        .actions(&[
            Action::activate(P0, TEFERI, 0),
            Action::Resolve,
            Action::AdvanceTo {
                turn: 1,
                step: TurnStep::End,
            },
            Action::Resolve,
            Action::choose(P0, DecisionKind::ChooseUpTo, LANDS[1]),
            Action::choose(P0, DecisionKind::ChooseUpTo, LANDS[0]),
            Action::assert(Assertion::Tapped {
                player: P0,
                card: LANDS[0],
                count: 0,
            }),
        ]);
    // The table is built from the decks, whatever their slots.
    let (t, _) = vellum_scenario::position(&CARDS, &UNTAP).unwrap_or_else(|e| panic!("{e}"));
    for slots in Slots::ALL {
        let mut untapped = Vec::new();
        vellum_scenario::watch_with(&CARDS, &UNTAP, slots, |s, events| {
            for event in events {
                if let Event::Untap { object } = event {
                    untapped.push(s.definition_name(&t, object.slot));
                }
            }
        })
        .unwrap_or_else(|e| panic!("{slots:?} slots: {e}"));
        assert_eq!(untapped, LANDS, "{slots:?} slots");
    }
}

/// The bar for a supported card (architecture §17.3): "every one of its abilities is exercised
/// by at least one scenario", and so is every way to cast it. Any card's scenarios may
/// exercise another's: the basic lands' mana abilities pay for everything.
#[test]
fn every_ability_and_casting_option_is_exercised_by_a_scenario() {
    use vellum_engine::coverage;

    coverage::start();
    for (_, scenarios) in crate::scenarios()
        .iter()
        .copied()
        .chain(crate::library::by_card())
        .chain(crate::derive::all().iter().copied())
    {
        for scenario in scenarios {
            // `every_card_has_scenarios_and_they_pass` reports failures.
            let _ = vellum_scenario::run(&CARDS, scenario);
        }
    }
    let hits = coverage::take();
    // What no scenario can exercise yet, and why. An entry a scenario exercises fails too, so
    // the list stays current.
    let unreachable: [(&str, &str); 0] = [];
    let mut missed = Vec::new();
    let mut reached = Vec::new();
    for (what, address) in crate::parts() {
        let known = unreachable.iter().any(|&(u, _)| u == what);
        match (hits.contains(&address), known) {
            (false, false) => missed.push(what),
            (true, true) => reached.push(what),
            _ => {}
        }
    }
    assert!(
        missed.is_empty(),
        "no scenario exercises:\n{}",
        missed.join("\n")
    );
    assert!(
        reached.is_empty(),
        "a scenario now exercises, so drop it from `unreachable`:\n{}",
        reached.join("\n")
    );
}

#[test]
fn the_dump_is_valid_json_with_every_scenario() {
    let json: serde_json::Value =
        serde_json::from_str(&vellum_scenario::to_json(&CARDS, crate::scenarios())).unwrap();
    let total: usize = crate::scenarios().iter().map(|(_, s)| s.len()).sum();
    assert_eq!(json.as_array().unwrap().len(), total);
    let cards = crate::scenarios()
        .iter()
        .flat_map(|(card, cases)| cases.iter().map(move |_| card));
    for (entry, card) in json.as_array().unwrap().iter().zip(cards) {
        assert_eq!(entry["card"], *card);
    }
}

/// A paused body's looks stay known (architecture §13): while Elite Spellbinder asks whether
/// to exile a card, its controller knows the hand it looked at, so a state determinized from
/// what they know replays to the same choice of cards.
#[test]
fn a_question_after_a_look_keeps_the_look() {
    let p0 = &[(1, names::ELITE_SPELLBINDER), (3, names::PLAINS)];
    let p1 = &[
        (1, names::THIEVING_SKYDIVER),
        (1, names::SPHINX_OF_FALSE_CONCLUSIONS),
        (1, names::ISLAND),
    ];
    let t = GameTable::new(Format::CONSTRUCTED, &CARDS, [p0, p1]).unwrap();
    let mut s = State::new(&t, 1, Profile::EXACT).unwrap();
    s.board().begin_at(1, Seat::P0, TurnStep::PrecombatMain);
    for player in Seat::BOTH {
        for slot in s.library(player).to_vec() {
            let land = s.copiable(slot).face(&t).types.contains(Types::LAND);
            let zone = if player == Seat::P0 && land {
                Zone::Battlefield
            } else {
                Zone::Hand
            };
            s.board().place(slot, zone).unwrap();
        }
    }
    let mut x = Scratch::new();
    let question = loop {
        match next(&mut s, &t, &mut x, &mut Replay) {
            Step::Decide(d) if d.kind == DecisionKind::YesNo => break d,
            Step::Decide(d) => {
                let cast = (0..d.len() as u16)
                    .map(Choice)
                    .find(|&c| matches!(d.candidates.option(c), Some(Opt::Cast { .. })));
                apply(&mut s, &t, &mut x, &mut Replay, cast.unwrap_or(Choice(0)));
            }
            Step::Over(o) => panic!("the game ended: {o:?}"),
        }
    };
    assert_eq!(question.player, Seat::P0);
    let hand = s.zone(ZoneKey::Of(Seat::P1, Zone::Hand));
    assert!(
        hand.all(|slot| s.knows(Seat::P0, slot)),
        "player 0 forgot a card of {hand:?}"
    );
    let choices = |s: &mut State| {
        let mut x = Scratch::new();
        apply(s, &t, &mut x, &mut Replay, Choice(0));
        match next(s, &t, &mut x, &mut Replay) {
            Step::Decide(d) => d,
            Step::Over(o) => panic!("the game ended: {o:?}"),
        }
    };
    let mut det = Observation::new(&s, Seat::P0).determinize(&t, &mut SplitMix64::new(9));
    let real = choices(&mut s);
    assert_eq!(real.kind, DecisionKind::ChooseObject);
    assert_eq!(choices(&mut det), real);
}

/// Trinket Mage's search shows its controller the whole library
/// ([CR 701.23a](https://yawgatog.com/resources/magic-rules/#R70123a)), and the shuffle after
/// it, though nothing is found, leaves none of it known
/// ([CR 701.24a](https://yawgatog.com/resources/magic-rules/#R70124a)): what the oracles,
/// shuffling on their own, cannot check.
#[test]
fn a_search_that_finds_nothing_still_shuffles() {
    use vellum_scenario::{Action, P0, P1, Permanent, Pick, Scenario};
    const ISLANDS: &[Permanent] = &[Permanent::new(names::ISLAND); 3];
    const SEARCH: Scenario = Scenario::new("Trinket Mage finds nothing")
        .hand(P0, &[names::TRINKET_MAGE])
        .permanents(P0, ISLANDS)
        .library(P0, &[names::MANA_CRYPT, names::OUST, names::PLAINS])
        .library(P1, &[names::PLAINS])
        .actions(&[
            Action::cast(P0, names::TRINKET_MAGE),
            Action::Resolve,
            Action::Resolve,
            Action::answer(P0, DecisionKind::YesNo, Pick::Yes),
            Action::answer(P0, DecisionKind::ChooseUpTo, Pick::Done),
            // Player 0 has nothing more to do: the next decision is player 1's turn.
            Action::pass(P1),
        ]);
    let mut known = Vec::new();
    vellum_scenario::visit(&CARDS, &SEARCH, |_, s, d| {
        let library = s.zone(ZoneKey::Of(Seat::P0, Zone::Library));
        let count = library.filter(|slot| s.knows(Seat::P0, slot)).count();
        known.push((d.kind, count));
    })
    .unwrap();
    let searching = known
        .iter()
        .find(|&&(kind, _)| kind == DecisionKind::ChooseUpTo);
    assert_eq!(searching, Some(&(DecisionKind::ChooseUpTo, 3)));
    assert_eq!(known.last(), Some(&(DecisionKind::Priority, 0)));
}

/// A discard to hand size in the cleanup step triggers Currency Converter, so the active
/// player gets priority there and, once the trigger has resolved, another cleanup step begins
/// ([CR 514.3a](https://yawgatog.com/resources/magic-rules/#R5143a)): "If so, those
/// state-based actions are performed, then those triggered abilities are put on the stack,
/// then the active player gets priority. ... Once the stack is empty and all
/// players pass in succession, another cleanup step begins." Not an oracle scenario: the Forge
/// harness cannot script cleanup discards.
#[test]
fn a_cleanup_discard_triggers_currency_converter() {
    use vellum_scenario::{Action, Assertion, P0, P1, Permanent, Pick, Scenario};
    const HAND: &[&str] = &[names::ISLAND; 8];
    const DISCARD: Scenario = Scenario::new("Currency Converter exiles a cleanup discard")
        .at(3, P0, TurnStep::End)
        .permanents(P0, &[Permanent::new(names::CURRENCY_CONVERTER)])
        .hand(P0, HAND)
        .library(P0, &[names::PLAINS])
        .library(P1, &[names::PLAINS, names::PLAINS])
        .actions(&[
            Action::pass(P0),
            // Eight Islands: discarding one is no question.
            Action::assert(Assertion::Stack { count: 1 }),
            Action::Resolve,
            Action::answer(P0, DecisionKind::YesNo, Pick::Yes),
            Action::assert(Assertion::Count {
                player: P0,
                zone: Zone::Exile,
                card: Some(names::ISLAND),
                count: 1,
            }),
            Action::pass(P0),
            // Player 1's turn: the second cleanup step had nothing to do.
            Action::pass(P0),
        ]);
    let mut seen = Vec::new();
    vellum_scenario::visit(&CARDS, &DISCARD, |_, s, d| {
        seen.push((s.turn().number(), s.turn().step(), d.player, d.kind));
    })
    .unwrap();
    let cleanup = |player, kind| (3, TurnStep::Cleanup, player, kind);
    assert_eq!(
        seen,
        [
            (3, TurnStep::End, Seat::P0, DecisionKind::Priority),
            // The trigger on the stack, in the cleanup step.
            cleanup(Seat::P0, DecisionKind::Priority),
            cleanup(Seat::P0, DecisionKind::YesNo),
            cleanup(Seat::P0, DecisionKind::Priority),
            // The next cleanup step ends the turn.
            (4, TurnStep::Upkeep, Seat::P0, DecisionKind::Priority),
        ]
    );
}

/// A manifested card is known to its controller alone while it is face down (CR 708.5), and
/// to both players once it leaves the battlefield
/// ([CR 708.9](https://yawgatog.com/resources/magic-rules/#R7089)): "If a face-down permanent
/// ... moves from the battlefield to any other zone, its owner must reveal it to all players as
/// they move it." Here it goes to a library, a hidden zone, where only that reveal tells the
/// other player. A state determinized for them meanwhile keeps the permanent face down,
/// whatever card it deals there.
#[test]
fn a_face_down_card_is_hidden_until_it_leaves() {
    let scenario = fixtures::FACE_DOWN_CREATURE_LEAVES;
    let mut snapcaster = None;
    let mut known = Vec::new();
    vellum_scenario::visit(&CARDS, scenario, |t, s, d| {
        let face_down = s
            .battlefield()
            .iter()
            .copied()
            .find(|&slot| s.object(slot).face() == FaceIx::DOWN);
        if let Some(slot) = face_down {
            snapcaster = Some(slot);
            let det = Observation::new(s, Seat::P1).determinize(t, &mut SplitMix64::new(3));
            assert_eq!(det.object(slot).face(), FaceIx::DOWN);
            det.check_invariants(t).unwrap();
        }
        if let Some(slot) = snapcaster {
            known.push((d.kind, s.knows(Seat::P0, slot), s.knows(Seat::P1, slot)));
        }
    })
    .unwrap();
    let face_down = &known[..known.len() - 1];
    assert!(!face_down.is_empty());
    assert!(face_down.iter().all(|&(_, p0, p1)| p0 && !p1), "{known:?}");
    assert_eq!(known.last(), Some(&(DecisionKind::Priority, true, true)));
}

/// A token copying a face-down permanent is a face-up 2/2 with no text and no name: face down
/// is a status, which isn't copied (CR 707.2), and the face-down values are what is
/// ([CR 708.2](https://yawgatog.com/resources/magic-rules/#R7082)). It is a token of no card in
/// either deck, so neither player learns the card behind the original from it, and it can't be
/// turned face up (CR 701.40b).
#[test]
fn a_copy_of_a_face_down_permanent_hides_its_card() {
    let scenario = fixtures::COPY_FACE_DOWN_PERMANENT;
    let mut last = None;
    vellum_scenario::visit(&CARDS, scenario, |t, s, d| {
        last = Some((t.clone(), *s, *d));
    })
    .unwrap();
    let (t, s, d) = last.expect("a decision");
    let copy = s
        .battlefield()
        .iter()
        .copied()
        .find(|&slot| s.object(slot).is_token())
        .expect("the copy");
    assert_eq!(s.controller(copy), Seat::P1);
    assert_eq!(s.object(copy).face(), FaceIx::FRONT);
    assert_eq!(
        s.copiable(copy).record(&t).0,
        t.face_down_copy::<vellum_engine::Small>()
    );
    assert_eq!(s.card_behind(copy), None);
    assert!(s.knows(Seat::P0, copy) && s.knows(Seat::P1, copy));
    let derived = s.derived(copy);
    assert_eq!((derived.power, derived.toughness), (2, 2));
    assert!(
        !(0..d.len() as u16)
            .any(|i| matches!(d.candidates.option(Choice(i)), Some(Opt::TurnFaceUp(_)))),
        "{d:?}"
    );
}

/// Turning a face-down permanent face up (CR 116.2b) asks how to pay its mana cost when the
/// payments differ in what they leave floating, and turns it face up once paid: two Islands,
/// or an Island and Mana Crypt with {C} left over. Not an oracle scenario: the exporters script
/// no payment plans.
#[test]
fn turning_face_up_asks_for_a_payment_plan() {
    use vellum_scenario::{Action, Assertion, P0, P1, Permanent, Pick, Scenario};
    const PLAN: Scenario = Scenario::new("A face-down Snapcaster Mage turns up with Mana Crypt")
        .at(3, P0, TurnStep::PrecombatMain)
        .permanents(
            P0,
            &[
                Permanent::new(names::SNAPCASTER_MAGE).face_down(),
                Permanent::new(names::ISLAND),
                Permanent::new(names::ISLAND),
                Permanent::new(names::MANA_CRYPT),
            ],
        )
        .library(P0, &[names::PLAINS])
        .library(P1, &[names::PLAINS])
        .actions(&[
            Action::TurnFaceUp {
                player: P0,
                card: names::SNAPCASTER_MAGE,
            },
            Action::assert(Assertion::Decision {
                player: P0,
                kind: DecisionKind::PaymentPlan,
                candidates: 2,
            }),
            Action::answer(P0, DecisionKind::PaymentPlan, Pick::Plan { i: 1 }),
            Action::assert(Assertion::FaceDown {
                player: P0,
                card: names::SNAPCASTER_MAGE,
                count: 0,
            }),
            Action::assert(Assertion::Tapped {
                player: P0,
                card: names::MANA_CRYPT,
                count: 1,
            }),
            Action::assert(Assertion::Tapped {
                player: P0,
                card: names::ISLAND,
                count: 1,
            }),
            Action::assert(Assertion::Pt {
                player: P0,
                card: names::SNAPCASTER_MAGE,
                token: false,
                power: 2,
                toughness: 1,
            }),
        ]);
    vellum_scenario::run(&CARDS, &PLAN).unwrap_or_else(|e| panic!("{e}"));
}

/// The slot of the permanent named `name`.
fn permanent_named(t: &GameTable, s: &State, name: &str) -> vellum_engine::Slot {
    s.battlefield()
        .iter()
        .copied()
        .find(|&slot| s.definition_name(t, slot) == name)
        .unwrap()
}

/// Currency Converter's "{T}: Put a card exiled with this artifact into its owner's
/// graveyard" does nothing until a card is exiled with it (CR 607.2a), and then does.
#[test]
fn currency_converters_return_is_pointless_until_it_exiles_a_card() {
    use vellum_engine::card::ObjectAbility;
    let scenario = fixtures::CURRENCY_CONVERTER;
    let mut seen = Vec::new();
    vellum_scenario::visit(&CARDS, scenario, |t, s, d| {
        if d.kind == DecisionKind::Priority && d.player == Seat::P0 {
            let converter = permanent_named(t, s, names::CURRENCY_CONVERTER);
            seen.push((
                vellum_engine::pointless(s, t, converter, ObjectAbility::own(2)),
                s.linked(LinkKind::ExiledWith, s.object_ref(converter))
                    .count(),
            ));
        }
    })
    .unwrap();
    assert_eq!(seen.first(), Some(&(true, 0)));
    assert_eq!(seen.last(), Some(&(false, 2)));
    // Its loot is never pointless.
    assert!(
        seen.iter()
            .all(|&(pointless, exiled)| pointless == (exiled == 0))
    );
}

/// A profile that hides activations that would do nothing from a player leaves this one out
/// for them; every other profile offers it, as the rules do (CR 602.2).
#[test]
fn a_hidden_pointless_activation_is_left_out() {
    use vellum_engine::card::ObjectAbility;
    use vellum_scenario::{P0, Permanent, Scenario};
    const SETUP: Scenario = Scenario::new("Currency Converter with nothing exiled")
        .at(3, P0, TurnStep::PrecombatMain)
        .permanents(P0, &[Permanent::new(names::CURRENCY_CONVERTER)])
        .hand(P0, &[names::ISLAND])
        .library(P0, &[names::PLAINS])
        .library(vellum_scenario::P1, &[names::PLAINS]);
    let offers_return = |profile: Profile| {
        let (t, mut s) = vellum_scenario::position(&CARDS, &SETUP).unwrap();
        s.set_profile(profile);
        let converter = permanent_named(&t, &s, names::CURRENCY_CONVERTER);
        let Step::Decide(d) = next(&mut s, &t, &mut Scratch::new(), &mut Replay) else {
            panic!("a decision");
        };
        assert_eq!(d.kind, DecisionKind::Priority);
        (0..d.len() as u16).any(|i| {
            d.candidates.option(Choice(i))
                == Some(Opt::Activate {
                    slot: converter,
                    ability: ObjectAbility::own(2),
                })
        })
    };
    assert!(!offers_return(Profile::SMART));
    assert!(offers_return(Profile::EXACT));
    assert!(offers_return(Profile {
        hides_pointless: PlayerSet::only(Seat::P1),
        group_picks: PlayerSet::only(Seat::P1),
        passes_identical_triggers: PlayerSet::only(Seat::P1),
        ..Profile::SMART
    }));
    assert!(!offers_return(Profile {
        hides_pointless: PlayerSet::only(Seat::P0),
        group_picks: PlayerSet::only(Seat::P0),
        passes_identical_triggers: PlayerSet::only(Seat::P0),
        ..Profile::SMART
    }));
}

/// A player offered pointless activations quietly may still tap Currency Converter with nothing
/// exiled, but it makes no stop of its own: with nothing else to do, their turn plays on to
/// their next one, where a drawn land stops them. Once a card is exiled with it, it does stop
/// them (CR 602.2, CR 117.3d).
#[test]
fn a_quiet_pointless_activation_makes_no_stop() {
    use vellum_engine::card::ObjectAbility;
    use vellum_scenario::{P0, P1, Permanent, Scenario};
    const SETUP: Scenario = Scenario::new("Currency Converter alone")
        .at(3, P0, TurnStep::PrecombatMain)
        .permanents(P0, &[Permanent::new(names::CURRENCY_CONVERTER)])
        .library(P0, &[names::PLAINS, names::PLAINS])
        .library(P1, &[names::PLAINS, names::PLAINS]);
    // The turn and step of P0's first priority decision, and whether it offered the {T}.
    let first_stop = |profile: Profile| {
        let (t, mut s) = vellum_scenario::position(&CARDS, &SETUP).unwrap();
        s.set_profile(profile);
        let converter = permanent_named(&t, &s, names::CURRENCY_CONVERTER);
        let mut x = Scratch::new();
        loop {
            let Step::Decide(d) = next(&mut s, &t, &mut x, &mut Replay) else {
                panic!("a decision");
            };
            if d.player == Seat::P0 && d.kind == DecisionKind::Priority {
                let offered = (0..d.len() as u16).any(|i| {
                    d.candidates.option(Choice(i))
                        == Some(Opt::Activate {
                            slot: converter,
                            ability: ObjectAbility::own(2),
                        })
                });
                return (s.turn().number(), s.turn().step(), offered);
            }
            apply(&mut s, &t, &mut x, &mut Replay, Choice(0));
        }
    };
    let offered = Profile {
        hides_pointless: PlayerSet::only(Seat::P1),
        group_picks: PlayerSet::only(Seat::P1),
        passes_identical_triggers: PlayerSet::only(Seat::P1),
        ..Profile::SMART
    };
    assert_eq!(
        first_stop(offered),
        (3, TurnStep::PrecombatMain, true),
        "offered loudly, it stops"
    );
    assert_eq!(
        first_stop(Profile {
            quiet_pointless: Some(Seat::P0),
            ..offered
        }),
        (5, TurnStep::PrecombatMain, true),
        "offered quietly, the turn plays on to a drawn land"
    );
}

/// A token sacrificed for mana is still in the graveyard during casting, but
/// [CR 111.6](https://yawgatog.com/resources/magic-rules/#R1116) says "A token isn't a card".
/// This transient-state fixture stays in Rust: the oracle exporters cannot seed its token.
#[test]
fn sacrificed_mana_token_cannot_pay_a_graveyard_card_cost() {
    use vellum_scenario::{Action, Assertion, P0, Permanent, Scenario};
    const SCENARIO: Scenario =
        Scenario::new("Abhorrent Oculus pays with Treasure without exiling the token")
            .permanents(
                P0,
                &[
                    Permanent::new(names::ISLAND),
                    Permanent::new(names::ISLAND),
                    Permanent::token(crate::tokens::TREASURE_TOKEN),
                    Permanent::new(names::CURRENCY_CONVERTER).tapped(),
                ],
            )
            .hand(P0, &[names::ABHORRENT_OCULUS])
            .graveyard(P0, &[names::ISLAND; 6])
            .actions(&[
                Action::cast(P0, names::ABHORRENT_OCULUS),
                Action::assert(Assertion::Count {
                    player: P0,
                    zone: Zone::Exile,
                    card: None,
                    count: 6,
                }),
                Action::assert(Assertion::Count {
                    player: P0,
                    zone: Zone::Exile,
                    card: Some(crate::tokens::TREASURE_TOKEN),
                    count: 0,
                }),
                Action::Resolve,
                Action::assert(Assertion::Pt {
                    player: P0,
                    card: names::ABHORRENT_OCULUS,
                    token: false,
                    power: 5,
                    toughness: 5,
                }),
            ]);
    vellum_scenario::run(&CARDS, &SCENARIO).unwrap();
}

/// Every engine payment mode completes mana before an additional card cost (CR 601.2h).
#[test]
fn each_payment_mode_finishes_mana_before_exile_choices() {
    use vellum_engine::Payment;
    use vellum_engine::event::Event;
    use vellum_scenario::{P0, Permanent, Scenario};
    const SETUP: Scenario = Scenario::new("payment modes before exile")
        .permanents(P0, &[Permanent::new(names::ISLAND); 3])
        .hand(P0, &[names::ABHORRENT_OCULUS])
        .graveyard(
            P0,
            &[
                names::ISLAND,
                names::PLAINS,
                names::OUST,
                names::REPRIEVE,
                names::COUNTERSPELL,
                names::STOCK_UP,
                names::THIRST_FOR_DISCOVERY,
            ],
        );
    for payment in [Payment::KeepMostPayable, Payment::Greedy, Payment::Manual] {
        let (t, mut s) = vellum_scenario::position(&CARDS, &SETUP).unwrap();
        s.set_profile(Profile {
            payment,
            stops: vellum_engine::Stops::Forced,
            full_control: Some(P0),
            ..Profile::EXACT
        });
        let mut x = Scratch::recording();
        let Step::Decide(d) = next(&mut s, &t, &mut x, &mut Replay) else {
            panic!("cast offered")
        };
        let cast = (0..d.len())
            .map(|i| Choice(u16::try_from(i).unwrap()))
            .find(|&c| matches!(d.candidates.option(c), Some(Opt::Cast { .. })))
            .unwrap();
        apply(&mut s, &t, &mut x, &mut Replay, cast);
        let mut manual = 0;
        loop {
            let Step::Decide(d) = next(&mut s, &t, &mut x, &mut Replay) else {
                panic!("cost choice")
            };
            if d.prompt.purpose == Purpose::ExileCost {
                break;
            }
            assert_eq!(d.kind, DecisionKind::ManaPayment);
            manual += 1;
            apply(&mut s, &t, &mut x, &mut Replay, Choice(0));
        }
        assert_eq!(manual, if payment == Payment::Manual { 3 } else { 0 });
        assert_eq!(
            s.battlefield()
                .iter()
                .filter(|&&slot| s.object(slot).is_tapped())
                .count(),
            3
        );
        assert_eq!(s.graveyard(P0).len(), 7);
        x.events.drain().for_each(drop);
        loop {
            apply(&mut s, &t, &mut x, &mut Replay, Choice(0));
            let Step::Decide(after) = next(&mut s, &t, &mut x, &mut Replay) else {
                panic!("cast finishes")
            };
            assert!(
                !x.events
                    .drain()
                    .any(|e| matches!(e, Event::Mana { .. } | Event::Tap { .. })),
                "cost completion never pays twice"
            );
            if after.prompt.purpose != Purpose::ExileCost {
                break;
            }
        }
        assert_eq!(s.graveyard(P0).len(), 1);
        assert_eq!(s.stack().len(), 1);
    }
}
