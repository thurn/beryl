//! The pick shape's prompts answered by clicks alone: a priority, a choice of
//! targets, and a choice among permanents on the table. Each test holds the prompt's state
//! after each click of one worked example to a text written by hand from what the screen
//! shows, and checks that the clicks end where the picks a UI holding the prompt's
//! state itself would send end.

use crate::play;

use play::{Casts, Play, SESSION, cards};
use vellum_cards::CARDS;
use vellum_cards::names::{
    COUNTERSPELL, ELITE_SPELLBINDER, GET_LOST, ISLAND, KAPPA_CANNONEER, LLANOWAR_ELVES, MANA_CRYPT,
    MANA_TITHE, OUST, PLAINS, REPRIEVE, SNAPCASTER_MAGE, STAFF_OF_THE_STORYTELLER, STOCK_UP,
    TEFERI_HERO_OF_DOMINARIA, TEFERI_TIME_RAVELER, THUNDERTRAP_TRAINER, TIME_SPIRAL, TUNDRA,
    WIREWOOD_SYMBIOTE,
};
use vellum_engine::card::Purpose;
use vellum_engine::{Seat, TurnStep};
use vellum_scenario::{P0, P1, Permanent, Scenario};
use vellum_session::prompt::{ButtonId, Click, ClickRequest, ShapeBody};
use vellum_session::protocol::ObjectId;
use vellum_session::protocol::{Candidate, Kind, Side, ZoneName};
use vellum_session::replay::{Entry, ReplayFile};
use vellum_session::save::Kind as SavedKind;
use vellum_session::{Game, SessionError, StartGame, Status, StopsSetting};

/// The choices of the log from entry `from` on: the kind of decision each answered and
/// whether it continues the one before.
fn choices(play: &Play, from: usize) -> Vec<(SavedKind, bool)> {
    (play.game.replay().log[from..].iter())
        .filter_map(|entry| match entry {
            Entry::Choice(chosen) => Some((chosen.what.as_ref()?.kind, chosen.continuation)),
            _ => None,
        })
        .collect()
}

/// The human's main phase with two Islands, a Mana Crypt and a Counterspell in hand, and an
/// Island and a Tundra to pay with.
const MAIN_PHASE: Scenario = Scenario::new("priority")
    .at(3, P0, TurnStep::PrecombatMain)
    .hand(P0, &[ISLAND, ISLAND, MANA_CRYPT, COUNTERSPELL])
    .permanents(P0, &[Permanent::new(ISLAND), Permanent::new(TUNDRA)])
    .library(P0, &[PLAINS; 6])
    .library(P1, &[PLAINS; 6]);

/// A priority marks what can be played or cast, not what only makes mana or cannot be cast,
/// and its buttons pass. A card with one way to use it is used by a click; one with several
/// opens the choice among them.
#[test]
fn a_priority_is_answered_by_a_click_on_a_card_or_its_pass_button() {
    let mut play = Play::scenario(&MAIN_PHASE);
    let islands = play.named(ISLAND, ZoneName::Hand, Side::YOU);
    let crypt = play.named(MANA_CRYPT, ZoneName::Hand, Side::YOU)[0];
    let counterspell = play.named(COUNTERSPELL, ZoneName::Hand, Side::YOU)[0];
    let tundra = play.named(TUNDRA, ZoneName::Battlefield, Side::YOU)[0];
    // Either Island plays, and Mana Crypt costs nothing; Counterspell has no spell to target. The
    // turn button says where passing leads: no creature attacks, so to the second main phase.
    let open = format!(
        "pick priority: \n\
         picked 0 of 0..1\n\
         eligible {}\n\
         decline[Next | To Main 2]*\n",
        cards(&[islands[0], islands[1], crypt]),
    );
    assert_eq!(play.prompt(), open);
    // A card with nothing to do changes nothing.
    assert_eq!(play.on(counterspell).as_deref(), Some(open.as_str()));
    // The Tundra makes white or blue: two ways, so the choice among them opens over the
    // priority (tests/modes.rs), and its cancel button goes back.
    let ways = play.on(tundra).expect("the choice opens");
    assert!(ways.starts_with(&format!("mode act: Choose One\nabout #{tundra}\n")));
    assert!(
        ways.ends_with("[Tap Tundra for {U}] decline[Cancel]\n"),
        "{ways}"
    );
    assert_eq!(
        play.press(ButtonId::Decline).as_deref(),
        Some(open.as_str()),
        "the priority is as it was"
    );

    // The second Island in hand stands for the first, which the engine offers for both
    // (architecture §7.2): the click plays a land, as picking the candidate does.
    let mut picked = Play::scenario(&MAIN_PHASE);
    picked.choose(|c| matches!(c, Candidate::PlayLand { .. }));
    assert_eq!(play.on(islands[1]), None, "the click answers");
    assert_eq!(play.game.state(), picked.game.state());
    assert_eq!(play.game.replay().log, picked.game.replay().log);
    assert_eq!(
        play.named(ISLAND, ZoneName::Battlefield, Side::YOU).len(),
        2
    );

    // The land is played: the Mana Crypt is all that is left to mark. Passing by the button ends
    // the main phase, as picking the pass does.
    assert_eq!(
        play.prompt(),
        format!(
            "pick priority: \n\
             picked 0 of 0..1\n\
             eligible #{crypt}\n\
             decline[Next | To Main 2]*\n"
        )
    );
    picked.choose(|c| *c == Candidate::Pass);
    assert_eq!(play.press(ButtonId::Decline), None);
    assert_eq!(play.game.state(), picked.game.state());
    assert_eq!(play.view.turn.step, picked.view.turn.step);
}

/// P0 casts Oust with a creature on each side to aim it at.
const OUST_EITHER: Scenario = Scenario::new("target")
    .at(3, P0, TurnStep::PrecombatMain)
    .hand(P0, &[OUST, PLAINS])
    .permanents(
        P0,
        &[Permanent::new(PLAINS), Permanent::new(THUNDERTRAP_TRAINER)],
    )
    .permanents(P1, &[Permanent::new(ELITE_SPELLBINDER)])
    .library(P0, &[PLAINS; 6])
    .library(P1, &[PLAINS; 6]);

/// A single target is picked by a click. A removal aimed at the viewer's own permanent is
/// asked about first (UI Conventions, exception 7): the click picks it, marked as theirs,
/// and the prompt's buttons confirm it or take it back.
#[test]
fn a_target_is_picked_by_a_click_and_an_own_permanent_is_asked_about() {
    let mut play = Play::scenario(&OUST_EITHER);
    let oust = play.named(OUST, ZoneName::Hand, Side::YOU)[0];
    let mine = play.named(THUNDERTRAP_TRAINER, ZoneName::Battlefield, Side::YOU)[0];
    let theirs = play.named(ELITE_SPELLBINDER, ZoneName::Battlefield, Side::OPPONENT)[0];
    assert_eq!(play.on(oust), None, "casting Oust is a priority's click");
    assert!(play.decision().prompt.is(Purpose::Target));
    let open = format!(
        "pick target: Target a creature.\n\
         picked 0 of 1\n\
         warned #{mine}\n\
         eligible {}\n\
         cancel[Cancel] confirm(Submit 0)\n",
        cards(&[mine, theirs]),
    );
    assert_eq!(play.prompt(), open);
    let asked = format!(
        "pick target: Do you want to target Thundertrap Trainer?\n\
         picked 1 of 1: #{mine}\n\
         warned #{mine}\n\
         eligible #{theirs}\n\
         friendly-target #{mine}\n\
         confirm[Yes] decline[No]*\n"
    );
    assert_eq!(play.on(mine).as_deref(), Some(asked.as_str()));
    // Cancel takes the pick back, and so does a second click on it.
    assert_eq!(
        play.press(ButtonId::Decline).as_deref(),
        Some(open.as_str())
    );
    assert_eq!(play.on(mine).as_deref(), Some(asked.as_str()));
    assert_eq!(play.on(mine).as_deref(), Some(open.as_str()));
    // A click on the opponent's creature answers at once, as picking that target does.
    let mut picked = Play::scenario(&OUST_EITHER);
    picked.choose(|c| matches!(c, Candidate::Cast { .. }));
    picked.choose(|c| *c == Candidate::Object { slot: theirs });
    assert_eq!(play.on(theirs), None);
    assert_eq!(play.game.state(), picked.game.state());
    assert_eq!(play.game.replay().log, picked.game.replay().log);
    let spellbinders = |play: &Play| {
        play.named(ELITE_SPELLBINDER, ZoneName::Battlefield, Side::OPPONENT)
            .len()
    };
    assert_eq!(spellbinders(&play), 0, "it left the battlefield");

    // Confirming the warning aims Oust at the viewer's own creature.
    let mut own = Play::scenario(&OUST_EITHER);
    own.on(oust);
    own.on(mine);
    assert_eq!(own.press(ButtonId::Confirm), None);
    assert!(
        own.named(THUNDERTRAP_TRAINER, ZoneName::Battlefield, Side::YOU)
            .is_empty()
    );
    assert_eq!(spellbinders(&own), 1);
}

/// P0 casts Oust with two of the opponent's creatures to aim it at, one with ward.
const OUST_WARD: Scenario = Scenario::new("ward target")
    .at(3, P0, TurnStep::PrecombatMain)
    .hand(P0, &[OUST])
    .permanents(P0, &[Permanent::new(PLAINS)])
    .permanents(
        P1,
        &[
            Permanent::new(ELITE_SPELLBINDER),
            Permanent::new(KAPPA_CANNONEER),
        ],
    )
    .library(P0, &[PLAINS; 6])
    .library(P1, &[PLAINS; 6]);

/// A target with ward is asked about before the click answers, as Arena asks "Are You
/// Sure?" over "This target has Ward. Your spell will be countered unless you pay the Ward
/// cost." (`kQSea5k5YQs 9:41.5`): No takes the pick back, and Yes aims the spell at it.
#[test]
fn a_target_with_ward_is_asked_about() {
    let mut play = Play::scenario(&OUST_WARD);
    let oust = play.named(OUST, ZoneName::Hand, Side::YOU)[0];
    let kappa = play.named(KAPPA_CANNONEER, ZoneName::Battlefield, Side::OPPONENT)[0];
    let other = play.named(ELITE_SPELLBINDER, ZoneName::Battlefield, Side::OPPONENT)[0];
    assert_eq!(play.on(oust), None, "casting Oust is a priority's click");
    let open = play.prompt();
    assert!(open.contains(&format!("warned #{kappa}\n")), "{open}");
    let asked = play.on(kappa).expect("the ward target is asked about");
    assert!(asked.starts_with("pick target: Are You Sure?\n"), "{asked}");
    assert!(asked.ends_with("confirm[Yes] decline[No]*\n"), "{asked}");
    let prompt = &play.decision().prompt;
    assert_eq!(
        crate::common::english(&prompt.subtitle),
        "This target has Ward. Your spell will be countered unless you pay the Ward cost."
    );
    assert_eq!(
        play.press(ButtonId::Decline).as_deref(),
        Some(open.as_str())
    );
    // A target without ward answers at once.
    let mut picked = Play::scenario(&OUST_WARD);
    picked.on(oust);
    assert_eq!(picked.on(other), None);
    // Yes aims Oust at the ward creature. Its caster cannot pay {4}, so ward counters Oust.
    play.on(kappa);
    assert_eq!(play.press(ButtonId::Confirm), None);
    while play.named(OUST, ZoneName::Graveyard, Side::YOU).is_empty() {
        play.choose(|c| *c == Candidate::Pass);
    }
    assert_eq!(
        play.named(KAPPA_CANNONEER, ZoneName::Battlefield, Side::OPPONENT),
        [kappa]
    );
}

/// P0 holds Get Lost, with three creatures of their own and the Plains for it and for a Map.
const MAPS: Scenario = Scenario::new("own target")
    .at(3, P0, TurnStep::PrecombatMain)
    .hand(P0, &[GET_LOST])
    .permanents(
        P0,
        &[
            Permanent::new(PLAINS),
            Permanent::new(PLAINS),
            Permanent::new(PLAINS),
            Permanent::new(THUNDERTRAP_TRAINER),
            Permanent::new(ELITE_SPELLBINDER),
            Permanent::new(SNAPCASTER_MAGE),
        ],
    )
    .library(P0, &[PLAINS; 6])
    .library(P1, &[PLAINS; 6]);

/// A target of the viewer's own that the effect helps is not asked about, unlike one it would
/// take (UI Conventions, exception 7). Get Lost on their own creature is asked about, and
/// leaves them two Maps; a Map's "Target creature you control explores" warns of nothing,
/// and a click on a creature answers at once, as picking that target does.
#[test]
fn a_target_of_ones_own_that_is_helped_is_picked_unasked() {
    let to_the_map = || {
        let mut play = Play::scenario(&MAPS);
        let get_lost = play.named(GET_LOST, ZoneName::Hand, Side::YOU)[0];
        let snapcaster = play.named(SNAPCASTER_MAGE, ZoneName::Battlefield, Side::YOU)[0];
        assert_eq!(play.on(get_lost), None, "Get Lost is cast");
        let asked = play
            .on(snapcaster)
            .expect("its own creature is asked about");
        assert!(
            asked.starts_with("pick target: Do you want to target Snapcaster Mage?"),
            "{asked}"
        );
        assert_eq!(play.press(ButtonId::Confirm), None);
        play.choose(|c| matches!(c, Candidate::Activate { .. }));
        play
    };
    let mut play = to_the_map();
    let trainer = play.named(THUNDERTRAP_TRAINER, ZoneName::Battlefield, Side::YOU)[0];
    let spellbinder = play.named(ELITE_SPELLBINDER, ZoneName::Battlefield, Side::YOU)[0];
    assert!(play.decision().prompt.is(Purpose::Target));
    assert_eq!(
        play.prompt(),
        format!(
            "pick target: Target a creature you control.\n\
             picked 0 of 1\n\
             eligible {}\n\
             cancel[Cancel] confirm(Submit 0)\n",
            cards(&[trainer, spellbinder]),
        )
    );
    let mut picked = to_the_map();
    picked.choose(|c| *c == Candidate::Object { slot: trainer });
    assert_eq!(play.on(trainer), None, "the click answers");
    assert_eq!(play.game.state(), picked.game.state());
    assert_eq!(play.game.replay().log, picked.game.replay().log);
}

/// P0 casts a Mana Crypt, P1 answers it with Mana Tithe, and P0 holds a Counterspell.
const TITHED: Scenario = Scenario::new("stack targets")
    .at(3, P0, TurnStep::PrecombatMain)
    .hand(P0, &[MANA_CRYPT, COUNTERSPELL])
    .permanents(P0, &[Permanent::new(ISLAND), Permanent::new(ISLAND)])
    .hand(P1, &[MANA_TITHE])
    .permanents(P1, &[Permanent::new(PLAINS)])
    .library(P0, &[PLAINS; 6])
    .library(P1, &[PLAINS; 6]);

/// Among two or more spells on the stack none opens picked, and the pick waits for the
/// button, as in Arena's browser of the stack: a click on a spell picks it, one on another
/// takes its place, and none answers. The viewer's own spell, which a counter would take, is
/// asked about in the title while it is the one picked (UI Conventions, exception 7).
#[test]
fn a_target_among_spells_opens_unpicked_and_waits_for_its_button() {
    let tithed = || Play::against(&TITHED, Some(Box::new(Casts)));
    let mut play = tithed();
    let crypt = play.named(MANA_CRYPT, ZoneName::Hand, Side::YOU)[0];
    let counterspell = play.named(COUNTERSPELL, ZoneName::Hand, Side::YOU)[0];
    assert_eq!(play.on(crypt), None, "the Mana Crypt is cast");
    let tithe = play.named(MANA_TITHE, ZoneName::Stack, Side::OPPONENT)[0];
    assert_eq!(play.on(counterspell), None, "Counterspell is cast");
    assert!(play.decision().prompt.is(Purpose::Target));
    let open = format!(
        "pick target: Target a spell.\n\
         picked 0 of 1\n\
         warned #{crypt}\n\
         eligible {}\n\
         cancel[Cancel] confirm(Submit 0)\n",
        cards(&[crypt, tithe]),
    );
    assert_eq!(play.prompt(), open);
    let on_tithe = format!(
        "pick target: Target Mana Tithe\n\
         picked 1 of 1: #{tithe}\n\
         warned #{crypt}\n\
         eligible #{crypt}\n\
         hostile-target #{tithe}\n\
         cancel[Cancel] confirm[Submit 1]*\n"
    );
    assert_eq!(play.on(tithe).as_deref(), Some(on_tithe.as_str()));
    // The viewer's own spell takes the pick's place, and a second click on it leaves none.
    let on_crypt = format!(
        "pick target: Do you want to target Mana Crypt?\n\
         picked 1 of 1: #{crypt}\n\
         warned #{crypt}\n\
         eligible #{tithe}\n\
         friendly-target #{crypt}\n\
         cancel[Cancel] confirm[Submit 1]*\n"
    );
    assert_eq!(play.on(crypt).as_deref(), Some(on_crypt.as_str()));
    assert_eq!(play.on(crypt).as_deref(), Some(open.as_str()));
    assert_eq!(play.on(tithe).as_deref(), Some(on_tithe.as_str()));
    // The button answers, as picking the Mana Tithe does.
    let cast = |play: &mut Play, target: ObjectId| {
        play.choose(|c| matches!(c, Candidate::Cast { slot, .. } if *slot == crypt));
        play.choose(|c| matches!(c, Candidate::Cast { slot, .. } if *slot == counterspell));
        play.choose(|c| *c == Candidate::Object { slot: target });
    };
    let mut picked = tithed();
    cast(&mut picked, tithe);
    assert_eq!(play.press(ButtonId::Confirm), None);
    assert_eq!(play.game.state(), picked.game.state());
    assert_eq!(play.game.replay().log, picked.game.replay().log);

    // Asked about their own spell, the same button answers with it.
    let mut own = tithed();
    own.on(crypt);
    own.on(counterspell);
    assert_eq!(own.on(crypt).as_deref(), Some(on_crypt.as_str()));
    let mut picked = tithed();
    cast(&mut picked, crypt);
    assert_eq!(own.press(ButtonId::Confirm), None);
    assert_eq!(own.game.state(), picked.game.state());
    assert_eq!(own.game.replay().log, picked.game.replay().log);
}

/// P0 holds a Mana Crypt and a Counterspell in their main phase, with nothing to answer.
const UNOPPOSED: Scenario = Scenario::new("own spell")
    .at(3, P0, TurnStep::PrecombatMain)
    .hand(P0, &[MANA_CRYPT, COUNTERSPELL])
    .permanents(P0, &[Permanent::new(ISLAND), Permanent::new(ISLAND)])
    .library(P0, &[PLAINS; 6])
    .library(P1, &[PLAINS; 6]);

/// A counter aimed at the viewer's own spell, all there is to target, is asked about first
/// (UI Conventions, exception 7): the click picks it, marked as theirs, and the prompt's
/// buttons confirm it or take it back. Full control gives the viewer priority over their own
/// spell.
#[test]
fn a_counter_aimed_at_a_lone_own_spell_is_asked_about() {
    let unopposed = || {
        let mut play = Play::scenario(&UNOPPOSED);
        play.view = play.game.set_stops(StopsSetting::EXACT).unwrap();
        play
    };
    let mut play = unopposed();
    let crypt = play.named(MANA_CRYPT, ZoneName::Hand, Side::YOU)[0];
    let counterspell = play.named(COUNTERSPELL, ZoneName::Hand, Side::YOU)[0];
    assert_eq!(play.on(crypt), None, "the Mana Crypt is cast");
    assert_eq!(play.on(counterspell), None, "Counterspell is cast");
    assert!(play.decision().prompt.is(Purpose::Target));
    let open = format!(
        "pick target: Choose a target.\n\
         picked 0 of 1\n\
         warned #{crypt}\n\
         eligible #{crypt}\n\
         cancel[Cancel] confirm(Submit 0)\n"
    );
    assert_eq!(play.prompt(), open);
    let asked = format!(
        "pick target: Do you want to target Mana Crypt?\n\
         picked 1 of 1: #{crypt}\n\
         warned #{crypt}\n\
         friendly-target #{crypt}\n\
         confirm[Yes] decline[No]*\n"
    );
    assert_eq!(play.on(crypt).as_deref(), Some(asked.as_str()));
    // No takes the pick back.
    assert_eq!(
        play.press(ButtonId::Decline).as_deref(),
        Some(open.as_str())
    );
    assert_eq!(play.on(crypt).as_deref(), Some(asked.as_str()));
    // Yes answers, as picking the Mana Crypt does.
    let mut picked = unopposed();
    picked.choose(|c| matches!(c, Candidate::Cast { slot, .. } if *slot == crypt));
    picked.choose(|c| matches!(c, Candidate::Cast { slot, .. } if *slot == counterspell));
    picked.choose(|c| *c == Candidate::Object { slot: crypt });
    assert_eq!(play.press(ButtonId::Confirm), None);
    assert_eq!(play.game.state(), picked.game.state());
    assert_eq!(play.game.replay().log, picked.game.replay().log);
}

/// P1 casts a Mana Crypt in their main phase, and P0 holds a Counterspell.
const LONE_SPELL: Scenario = Scenario::new("lone spell")
    .at(2, P1, TurnStep::PrecombatMain)
    .hand(P0, &[COUNTERSPELL])
    .permanents(P0, &[Permanent::new(ISLAND), Permanent::new(ISLAND)])
    .hand(P1, &[MANA_CRYPT])
    .library(P0, &[PLAINS; 6])
    .library(P1, &[PLAINS; 6]);

/// With the opponent's spell alone on the stack, a spell that targets a spell takes it: no
/// prompt asks, and the log has the target as the session's answer. Full control asks.
#[test]
fn a_lone_opposing_spell_is_targeted_unasked() {
    let lone = || Play::against(&LONE_SPELL, Some(Box::new(Casts)));
    let mut play = lone();
    let counterspell = play.named(COUNTERSPELL, ZoneName::Hand, Side::YOU)[0];
    let crypt = play.named(MANA_CRYPT, ZoneName::Stack, Side::OPPONENT)[0];
    let from = play.game.replay().log.len();
    assert_eq!(play.on(counterspell), None, "Counterspell is cast");
    let log = &play.game.replay().log[from..];
    let taken: Vec<&Entry> = (log.iter())
        .filter(|entry| {
            matches!(entry, Entry::Auto(c)
            if c.what.as_ref().is_some_and(|w| w.kind == SavedKind::Target))
        })
        .collect();
    assert_eq!(taken.len(), 1, "the session took the target: {log:?}");
    assert!(
        !choices(&play, from)
            .iter()
            .any(|&(kind, _)| kind == SavedKind::Target),
        "the human was asked for the target: {log:?}"
    );
    // The Mana Crypt is countered.
    while play.object(crypt).zone == ZoneName::Stack {
        assert!(!play.decision().prompt.is(Purpose::Target));
        play.choose(|_| true);
    }
    assert_eq!(play.object(crypt).zone, ZoneName::Graveyard);

    // Under full control the target is a prompt, which a click answers.
    let mut exact = lone();
    exact.view = exact.game.set_stops(StopsSetting::EXACT).unwrap();
    assert_eq!(exact.on(counterspell), None, "Counterspell is cast");
    assert_eq!(
        exact.prompt(),
        format!(
            "pick target: Choose a target.\n\
             picked 0 of 1\n\
             eligible #{crypt}\n\
             cancel[Cancel] confirm(Submit 0)\n"
        )
    );
    assert_eq!(exact.on(crypt), None, "the click answers");
}

/// P0 casts Snapcaster Mage with an instant and a sorcery in their graveyard.
const SNAPCASTER: Scenario = Scenario::new("graveyard targets")
    .at(3, P0, TurnStep::PrecombatMain)
    .hand(P0, &[SNAPCASTER_MAGE])
    .permanents(P0, &[Permanent::new(ISLAND), Permanent::new(ISLAND)])
    .graveyard(P0, &[COUNTERSPELL, STOCK_UP])
    .library(P0, &[PLAINS; 6])
    .library(P1, &[PLAINS; 6]);

/// Targets in a graveyard are laid out in a tray, in the order the decision offers them, and
/// a click on one answers as a click on a permanent does.
#[test]
fn a_target_in_a_graveyard_is_picked_from_a_tray() {
    let mut play = Play::scenario(&SNAPCASTER);
    let snapcaster = play.named(SNAPCASTER_MAGE, ZoneName::Hand, Side::YOU)[0];
    let counterspell = play.named(COUNTERSPELL, ZoneName::Graveyard, Side::YOU)[0];
    let stock_up = play.named(STOCK_UP, ZoneName::Graveyard, Side::YOU)[0];
    assert_eq!(play.on(snapcaster), None, "Snapcaster Mage is cast");
    while !play.decision().prompt.is(Purpose::Target) {
        play.choose(|_| true);
    }
    let offered: Vec<String> = (play.decision().candidates.iter())
        .map(|c| match c.option {
            Candidate::Object { slot } => format!("#{slot}"),
            ref other => panic!("{other:?} is no card"),
        })
        .collect();
    assert_eq!(
        play.prompt(),
        format!(
            "pick target: Choose a target.\n\
             tray {}\n\
             picked 0 of 1\n\
             eligible {}\n\
             confirm(Submit 0)\n",
            offered.join(" "),
            cards(&[counterspell, stock_up]),
        )
    );
    let mut picked = Play::scenario(&SNAPCASTER);
    picked.choose(|c| matches!(c, Candidate::Cast { .. }));
    while !picked.decision().prompt.is(Purpose::Target) {
        picked.choose(|_| true);
    }
    picked.choose(|c| *c == Candidate::Object { slot: stock_up });
    assert_eq!(play.on(stock_up), None);
    assert_eq!(play.game.state(), picked.game.state());
    assert_eq!(play.game.replay().log, picked.game.replay().log);
}

/// P0's Wirewood Symbiote with one Elf to return, and a creature of P1's.
const SYMBIOTE: Scenario = Scenario::new("a target before a return cost")
    .at(3, P0, TurnStep::PrecombatMain)
    .permanents(
        P0,
        &[
            Permanent::new(WIREWOOD_SYMBIOTE),
            Permanent::new(LLANOWAR_ELVES),
        ],
    )
    .permanents(P1, &[Permanent::new(ELITE_SPELLBINDER)])
    .library(P0, &[PLAINS; 6])
    .library(P1, &[PLAINS; 6]);

/// "Return an Elf you control to its owner's hand: Untap target creature." asks for the
/// target first (CR 601.2c before 601.2h, by CR 602.2b), as Arena does. The target step shows
/// Cancel and a disabled Submit 0 as Arena's does (`0VsYGs88NXA 25:33.5`), so it reads as a
/// prompt of its own and a player does not take the click on the Elf for the cost's. The Elf
/// clicked as the target is clicked again to pay the cost.
#[test]
fn a_target_step_before_a_cost_has_its_own_buttons() {
    let mut play = Play::scenario(&SYMBIOTE);
    let symbiote = play.named(WIREWOOD_SYMBIOTE, ZoneName::Battlefield, Side::YOU)[0];
    let elf = play.named(LLANOWAR_ELVES, ZoneName::Battlefield, Side::YOU)[0];
    let theirs = play.named(ELITE_SPELLBINDER, ZoneName::Battlefield, Side::OPPONENT)[0];
    assert_eq!(play.on(symbiote), None, "the click activates the ability");
    assert!(play.decision().prompt.is(Purpose::Target));
    assert_eq!(
        play.prompt(),
        format!(
            "pick target: Target a creature.\n\
             picked 0 of 1\n\
             eligible {}\n\
             cancel[Cancel] confirm(Submit 0)\n",
            cards(&[symbiote, elf, theirs]),
        )
    );
    assert_eq!(play.on(elf), None, "the click answers the target");
    assert!(play.decision().prompt.is(Purpose::ReturnToHandCost));
    assert_eq!(
        play.prompt(),
        format!(
            "pick return-to-hand-cost: Return an Elf you control to its owner's hand.\n\
             picked 0 of 1\n\
             eligible #{elf}\n\
             cancel[Cancel] confirm(Submit 0)\n"
        )
    );
}

/// P0's Teferi, Time Raveler, with an artifact and a creature of P1's to return.
const TEFERI_RETURNS: Scenario = Scenario::new("up to one target")
    .at(3, P0, TurnStep::PrecombatMain)
    .permanents(P0, &[Permanent::new(TEFERI_TIME_RAVELER)])
    .permanents(
        P1,
        &[
            Permanent::new(STAFF_OF_THE_STORYTELLER),
            Permanent::new(ELITE_SPELLBINDER),
        ],
    )
    .library(P0, &[PLAINS; 6])
    .library(P1, &[PLAINS; 6]);

/// Teferi's −3, "Return up to one target artifact, creature, or enchantment to its owner's
/// hand": its third ability.
fn minus_three(c: &Candidate) -> bool {
    matches!(c, Candidate::Activate { ability: 2, .. })
}

/// "Up to one target" is one prompt: the count is taken with the target. A click on a target
/// announces one target and then it, as one answer to take back; the button announces none.
#[test]
fn up_to_one_target_is_one_prompt_whose_click_announces_the_count() {
    let mut play = Play::scenario(&TEFERI_RETURNS);
    let staff = play.named(
        STAFF_OF_THE_STORYTELLER,
        ZoneName::Battlefield,
        Side::OPPONENT,
    )[0];
    let spellbinder = play.named(ELITE_SPELLBINDER, ZoneName::Battlefield, Side::OPPONENT)[0];
    // Teferi has two loyalty abilities to choose between, a prompt the session does not hold
    // yet: the −3 is picked as its candidate.
    play.choose(minus_three);
    assert_eq!(play.decision().kind, Kind::TargetCount);
    let open = format!(
        "pick target: Target up to one artifact, creature, or enchantment.\n\
         picked 0 of 0..1\n\
         eligible {}\n\
         cancel[Cancel] decline[Submit 0]\n",
        cards(&[staff, spellbinder]),
    );
    assert_eq!(play.prompt(), open);
    let before = play.game.replay().log.len();
    let mut picked = Play::scenario(&TEFERI_RETURNS);
    picked.choose(minus_three);
    picked.choose(|c| *c == Candidate::Number { n: 1 });
    picked.choose(|c| *c == Candidate::Object { slot: staff });
    assert_eq!(play.on(staff), None);
    assert_eq!(play.game.state(), picked.game.state());
    assert!(
        play.named(
            STAFF_OF_THE_STORYTELLER,
            ZoneName::Battlefield,
            Side::OPPONENT
        )
        .is_empty(),
        "the Staff is returned"
    );
    // The count is the player's answer and the target its continuation.
    assert_eq!(
        choices(&play, before)[..2],
        [(SavedKind::TargetCount, false), (SavedKind::Target, true)]
    );
    // One undo takes back the whole prompt, which opens afresh.
    play.view = play.game.undo().unwrap();
    assert_eq!(play.prompt(), open);
    assert_eq!(play.decision().prompt.revision, 0);

    // The button announces no target: Teferi's −3 only draws.
    let mut none = Play::scenario(&TEFERI_RETURNS);
    none.choose(minus_three);
    picked = Play::scenario(&TEFERI_RETURNS);
    picked.choose(minus_three);
    picked.choose(|c| *c == Candidate::Number { n: 0 });
    assert_eq!(none.press(ButtonId::Decline), None);
    assert_eq!(none.game.state(), picked.game.state());
    assert_eq!(none.game.replay().log, picked.game.replay().log);
}

/// The human's turn, with Teferi, Hero of Dominaria to +1: a Plains, an Island and a Tundra,
/// all tapped, and a Counterspell in hand.
const TEFERI_UNTAPS: Scenario = Scenario::new("untap")
    .at(3, P0, TurnStep::PrecombatMain)
    .hand(P0, &[COUNTERSPELL])
    .permanents(
        P0,
        &[
            Permanent::new(TEFERI_HERO_OF_DOMINARIA),
            Permanent::new(PLAINS).tapped(),
            Permanent::new(ISLAND).tapped(),
            Permanent::new(TUNDRA).tapped(),
        ],
    )
    .permanents(P1, &[Permanent::new(ISLAND).tapped()])
    .library(P0, &[PLAINS; 6])
    .library(P1, &[PLAINS; 6]);

/// Plays Teferi's +1 and passes to the end step, where its untap asks.
fn to_the_untap(play: &mut Play) {
    play.choose(|c| matches!(c, Candidate::Activate { ability: 0, .. }));
    while play.decision().kind == Kind::Priority {
        play.choose(|c| *c == Candidate::Pass);
    }
    assert!(play.decision().prompt.is(Purpose::Untap));
}

/// An untap of up to two lands opens with the viewer's own lands picked that their hand
/// wants most; clicks pick and unpick, and the button says how many and answers.
#[test]
fn an_untap_opens_with_its_lands_picked_and_confirms_by_its_button() {
    let mut play = Play::scenario(&TEFERI_UNTAPS);
    to_the_untap(&mut play);
    let plains = play.named(PLAINS, ZoneName::Battlefield, Side::YOU)[0];
    let island = play.named(ISLAND, ZoneName::Battlefield, Side::YOU)[0];
    let tundra = play.named(TUNDRA, ZoneName::Battlefield, Side::YOU)[0];
    let theirs = play.named(ISLAND, ZoneName::Battlefield, Side::OPPONENT)[0];
    // Counterspell costs {U}{U}: only the Island and the Tundra together pay for it, so they
    // open picked. Two are picked, so no other land can be until one is unpicked.
    assert_eq!(
        play.prompt(),
        format!(
            "pick untap: Untap up to two lands.\n\
             picked 2 of 0..2: {both}\n\
             selected {both}\n\
             confirm[Submit 2]*\n",
            both = cards(&[island, tundra]),
        )
    );
    // Unpicking the Island leaves one picked and the rest to pick, the opponent's land too.
    assert_eq!(
        play.on(island).unwrap(),
        format!(
            "pick untap: Untap up to two lands.\n\
             picked 1 of 0..2: #{tundra}\n\
             eligible {}\n\
             selected #{tundra}\n\
             confirm[Submit 1]*\n",
            cards(&[plains, island, theirs]),
        )
    );
    assert_eq!(
        play.on(plains).unwrap(),
        format!(
            "pick untap: Untap up to two lands.\n\
             picked 2 of 0..2: #{tundra} #{plains}\n\
             selected {}\n\
             confirm[Submit 2]*\n",
            cards(&[tundra, plains]),
        )
    );
    // A third pick does nothing.
    let full = play.prompt();
    assert_eq!(play.on(island).unwrap(), full);
    assert_eq!(play.decision().prompt.revision, 2, "two clicks changed it");
    // The button untaps the two picked, as picking each as the engine offers it does: the
    // engine asks no more once two are chosen.
    let before = play.game.replay().log.len();
    let mut picked = Play::scenario(&TEFERI_UNTAPS);
    to_the_untap(&mut picked);
    picked.choose(|c| *c == Candidate::Object { slot: plains });
    picked.choose(|c| *c == Candidate::Object { slot: tundra });
    assert_eq!(play.press(ButtonId::Confirm), None);
    assert_eq!(play.game.state(), picked.game.state());
    // The first pick is the player's answer and the second its continuation.
    let untaps = choices(&play, before);
    assert_eq!(
        untaps[..2],
        [
            (SavedKind::ChooseUpTo, false),
            (SavedKind::ChooseUpTo, true)
        ]
    );

    // With none picked the one button says so and untaps none, as Arena's "Submit 0" does.
    let mut none = Play::scenario(&TEFERI_UNTAPS);
    to_the_untap(&mut none);
    none.on(island);
    assert_eq!(
        none.on(tundra).unwrap(),
        format!(
            "pick untap: Untap up to two lands.\n\
             picked 0 of 0..2\n\
             eligible {}\n\
             confirm[Submit 0]*\n",
            cards(&[plains, island, tundra, theirs]),
        )
    );
    picked = Play::scenario(&TEFERI_UNTAPS);
    to_the_untap(&mut picked);
    picked.choose(|c| *c == Candidate::Done);
    assert_eq!(
        none.press(ButtonId::Decline).as_deref(),
        Some(none.prompt().as_str()),
        "no such button is shown"
    );
    assert_eq!(none.press(ButtonId::Confirm), None);
    assert_eq!(none.game.state(), picked.game.state());
}

/// As [`TEFERI_UNTAPS`], with a second Island tapped, a Plains untapped, and a Reprieve to
/// hold up.
const TEFERI_UNTAPS_FOR_REPRIEVE: Scenario = Scenario::new("untap for a white instant")
    .at(3, P0, TurnStep::PrecombatMain)
    .hand(P0, &[REPRIEVE])
    .permanents(
        P0,
        &[
            Permanent::new(TEFERI_HERO_OF_DOMINARIA),
            Permanent::new(PLAINS).tapped(),
            Permanent::new(ISLAND).tapped(),
            Permanent::new(ISLAND).tapped(),
            Permanent::new(TUNDRA).tapped(),
            Permanent::new(PLAINS),
        ],
    )
    .permanents(P1, &[Permanent::new(ISLAND).tapped()])
    .library(P0, &[PLAINS; 6])
    .library(P1, &[PLAINS; 6]);

/// Where any land pays for what the hand holds, the untap opens on those that make the most
/// colors of mana: a dual land with the first of the rest.
#[test]
fn an_untap_prefers_the_lands_that_make_the_most_colors() {
    let mut play = Play::scenario(&TEFERI_UNTAPS_FOR_REPRIEVE);
    to_the_untap(&mut play);
    let tundra = play.named(TUNDRA, ZoneName::Battlefield, Side::YOU)[0];
    let ShapeBody::Pick { picked, .. } = &play.decision().prompt.body else {
        panic!("an untap is a pick the session holds");
    };
    // Reprieve costs {1}{W} and a Plains is untapped: any one land pays for it.
    assert_eq!(picked.len(), 2);
    assert!(picked.contains(&play::card(tundra)), "{picked:?}");
}

/// Two Teferis under one player's control, one of them tapped down a loyalty: the legend
/// rule asks which to keep.
const TWO_TEFERIS: Scenario = Scenario::new("legend rule")
    .at(3, P0, TurnStep::PrecombatMain)
    .permanents(
        P0,
        &[
            Permanent::new(TEFERI_HERO_OF_DOMINARIA),
            Permanent::new(TEFERI_HERO_OF_DOMINARIA).tapped(),
        ],
    )
    .library(P0, &[PLAINS; 6])
    .library(P1, &[PLAINS; 6]);

/// One permanent to choose among those on the table is a click: the legend to keep.
#[test]
fn the_legend_to_keep_is_picked_by_a_click() {
    let mut play = Play::scenario(&TWO_TEFERIS);
    assert!(play.decision().prompt.is(Purpose::LegendRule));
    let teferis = play.named(TEFERI_HERO_OF_DOMINARIA, ZoneName::Battlefield, Side::YOU);
    assert_eq!(
        play.prompt(),
        format!(
            "pick legend-rule: Choose the legendary permanent that you wish to keep. All others \
             will go to their owner's graveyard.\n\
             picked 0 of 1\n\
             eligible {}\n",
            cards(&teferis),
        )
    );
    let mut picked = Play::scenario(&TWO_TEFERIS);
    picked.choose(|c| *c == Candidate::Object { slot: teferis[1] });
    assert_eq!(play.on(teferis[1]), None);
    assert_eq!(play.game.state(), picked.game.state());
    assert_eq!(play.game.replay().log, picked.game.replay().log);
    assert_eq!(play.object(teferis[0]).zone, ZoneName::Graveyard);
    assert_eq!(play.object(teferis[1]).zone, ZoneName::Battlefield);
}

/// A click names the decision and the state of its prompt it was made on: one on another
/// decision or an earlier state is refused, and so is one where the session holds no state.
#[test]
fn a_click_on_another_decision_or_an_earlier_state_is_refused() {
    let mut play = Play::scenario(&TEFERI_UNTAPS);
    to_the_untap(&mut play);
    let plains = play.named(PLAINS, ZoneName::Battlefield, Side::YOU)[0];
    let stale = ClickRequest {
        decision: play.decision().id,
        revision: 0,
        click: Click::On {
            on: play::card(plains),
        },
    };
    let island = play.named(ISLAND, ZoneName::Battlefield, Side::YOU)[0];
    // The Island opens picked: a click unpicks it.
    play.on(island).unwrap();
    assert_eq!(
        play.game.click(stale),
        Err(SessionError::StalePrompt {
            revision: 0,
            open: 1
        })
    );
    let mut other = stale;
    other.decision.seq += 1;
    assert!(matches!(
        play.game.click(other),
        Err(SessionError::StaleDecision { .. })
    ));
    // A view drawn again shows the prompt as the clicks left it.
    let view = play.game.set_stops(StopsSetting::SMART).unwrap();
    let Status::Deciding { decision } = &view.status else {
        panic!("the untap is open");
    };
    assert_eq!(decision.prompt.revision, 1);
    assert_eq!(*decision.prompt, *play.decision().prompt);
}

fn owned(deck: &[(u8, &str)]) -> Vec<(u8, String)> {
    deck.iter().map(|&(n, name)| (n, name.to_owned())).collect()
}

/// A game played by clicks wherever the session holds the prompt's state, to a Time Spiral
/// whose untap of six interchangeable Islands is one click's run of picks, saves a record
/// that replays to the same game: the record holds the picks, never the clicks.
#[test]
fn a_save_made_through_clicks_replays() {
    let deck = owned(&[(40, ISLAND), (20, TIME_SPIRAL)]);
    let start = StartGame {
        format: vellum_session::Format::CONSTRUCTED,
        seed: 7,
        decks: vec![deck.clone(), deck],
        human: Some(Seat::P0),
        agents: StartGame::others(2, Some(Seat::P0), "random"),
        stops: StopsSetting::SMART,
        sideboards: Vec::new(),
    };
    let mut play = Play::seeded(&start);
    let mut untapped = 0;
    for _ in 0..600 {
        if untapped > 0 || matches!(play.view.status, Status::Over { .. }) {
            break;
        }
        let prompt = &play.decision().prompt;
        if prompt.is(Purpose::Untap) {
            let ShapeBody::Pick { picked, .. } = &prompt.body else {
                panic!("an untap is a pick the session holds");
            };
            let picked = picked.len();
            let before = play.game.replay().log.len();
            assert_eq!(play.press(ButtonId::Confirm), None);
            untapped = choices(&play, before).len();
            assert!(
                picked >= 2 && untapped >= picked,
                "{untapped} picks for {picked}"
            );
            continue;
        }
        if prompt.body == ShapeBody::Candidates {
            // A prompt whose state the session does not hold yet: its first candidate.
            play.choose(|_| true);
            continue;
        }
        let first = ButtonId::Option { index: 0 };
        if prompt.buttons.iter().any(|button| button.id == first) {
            // An answer offered as buttons, as the opening's are: the first.
            assert_eq!(play.press(first), None);
            continue;
        }
        // At a priority: cast a Time Spiral, or play an Island, or pass.
        let card = [TIME_SPIRAL, ISLAND]
            .into_iter()
            .filter_map(|name| play.named(name, ZoneName::Hand, Side::YOU).first().copied())
            .find(|&slot| prompt.marks.iter().any(|m| m.on == play::card(slot)));
        let answered = match card {
            Some(card) => play.on(card),
            None => play.press(ButtonId::Decline),
        };
        assert_eq!(answered, None);
    }
    assert!(untapped > 0, "no Time Spiral resolved");
    // Through the file as it is written: the log names what each pick did, never a click.
    let dir = std::env::temp_dir().join(format!("vellum-clicks-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("clicks.json");
    play.game.replay().save(&path).unwrap();
    let loaded = ReplayFile::load(&path, &vellum_cards::CARDS);
    std::fs::remove_dir_all(&dir).unwrap();
    let (replayed, view) = Game::from_replay(&CARDS, &loaded.unwrap(), SESSION).unwrap();
    assert_eq!(replayed.state(), play.game.state());
    assert_eq!(replayed.replay().log, play.game.replay().log);
    assert_eq!(view.status, play.view.status);
}
