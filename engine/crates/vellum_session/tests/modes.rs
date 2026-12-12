//! The mode and number shapes' prompts answered by clicks alone: the ways to use a
//! card clicked at a priority, the value of X, a card offered to cast, and the opening's
//! choices. Each test holds the prompt's state after each click to a text written by hand
//! from what the screen shows, and checks that the clicks end where the picks a UI
//! holding the prompt's state itself would send end.

use crate::play;

use play::{Play, cards};
use vellum_cards::names::{
    COUNTERSPELL, ELDRAZI_TEMPLE, ELITE_SPELLBINDER, ISLAND, KOZILEKS_COMMAND,
    MALCOLM_ALLURING_SCOUNDREL, MANA_CRYPT, PLAINS, REMOTE_ISLE, SNAPCASTER_MAGE, SWAMP,
    TEFERI_TIME_RAVELER, THIEVING_SKYDIVER, TROLL_OF_KHAZAD_DUM,
};
use vellum_engine::card::Purpose;
use vellum_engine::state::CounterKind;
use vellum_engine::{Seat, TurnStep};
use vellum_scenario::{P0, P1, Permanent, Scenario};
use vellum_session::prompt::{ButtonId, Click, ShapeBody};
use vellum_session::protocol::ObjectId;
use vellum_session::protocol::{Candidate, CastingName, Kind, Side, ZoneName};
use vellum_session::replay::Entry;
use vellum_session::save::Kind as SavedKind;
use vellum_session::{StartGame, StopsSetting};

/// The button of the answer at `index` of the open decision.
const fn option(index: u16) -> ButtonId {
    ButtonId::Option { index }
}

#[test]
fn tiered_modes_show_their_costs_and_wait_for_confirmation() {
    use vellum_cards::names::{FIRE_MAGIC, MOUNTAIN, WETLAND_SAMBAR};

    const BASE: Scenario = Scenario::new("Fire Magic tiers")
        .at(1, P0, TurnStep::PrecombatMain)
        .hand(P0, &[FIRE_MAGIC])
        .battlefield(P1, &[WETLAND_SAMBAR])
        .library(P0, &[PLAINS; 6])
        .library(P1, &[PLAINS; 6]);
    const ONE: &[&str] = &[MOUNTAIN];
    const SIX: &[&str] = &[MOUNTAIN, ISLAND, ISLAND, ISLAND, ISLAND, ISLAND];

    for (lands, legal) in [
        (ONE, [Some(0), None, None]),
        (SIX, [Some(0), Some(1), Some(2)]),
    ] {
        let mut play = Play::scenario(&BASE.battlefield(P0, lands));
        let spell = play.named(FIRE_MAGIC, ZoneName::Hand, Side::YOU)[0];
        assert_eq!(play.on(spell), None);
        let prompt = &play.decision().prompt;
        assert_eq!(crate::common::english(&prompt.title), "Tiered");
        let ShapeBody::Mode {
            selection: Some(selection),
            ..
        } = &prompt.body
        else {
            panic!("Fire Magic should ask which tier to use");
        };
        assert_eq!(
            selection
                .options
                .iter()
                .map(|o| o.additional_cost.as_deref())
                .collect::<Vec<_>>(),
            [Some("{0}"), Some("{2}"), Some("{5}")]
        );
        assert_eq!(
            selection
                .options
                .iter()
                .map(|o| o.candidate)
                .collect::<Vec<_>>(),
            legal
        );
        let index = legal.into_iter().flatten().last().unwrap();
        let unselected = play.prompt();
        assert!(unselected.contains("Submit 0"));
        assert_eq!(
            play.press(ButtonId::Confirm).as_deref(),
            Some(unselected.as_str())
        );
        let selected = play.press(option(index)).unwrap();
        assert!(selected.contains("Submit 1"));
        assert_eq!(
            play.press(option(index)).as_deref(),
            Some(unselected.as_str())
        );
        assert_eq!(
            play.press(option(index)).as_deref(),
            Some(selected.as_str())
        );
        assert_eq!(play.press(ButtonId::Confirm), None);
        assert!(!play.decision().prompt.is(Purpose::Modes));
    }
}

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

/// The index of the candidate of the open decision that `wanted` names.
fn index(play: &Play, wanted: impl Fn(&Candidate) -> bool) -> u16 {
    let at = (play.decision().candidates.iter()).position(|c| wanted(&c.option));
    at.expect("such a candidate") as u16
}

/// Whether a candidate casts with these of its face's optional costs.
fn casts(with: &'static [u8]) -> impl Fn(&Candidate) -> bool {
    move |c| matches!(c, Candidate::Cast { costs, .. } if costs == with)
}

/// The human's main phase with a Thieving Skydiver to cast, kicked or not, four Islands, and
/// an opponent's Mana Crypt for its kicker to steal.
const SKYDIVER: Scenario = Scenario::new("ways and x")
    .at(3, P0, TurnStep::PrecombatMain)
    .hand(P0, &[THIEVING_SKYDIVER])
    .permanents(
        P0,
        &[
            Permanent::new(ISLAND),
            Permanent::new(ISLAND),
            Permanent::new(ISLAND),
            Permanent::new(ISLAND),
        ],
    )
    .permanents(P1, &[Permanent::new(MANA_CRYPT)])
    .library(P0, &[PLAINS; 6])
    .library(P1, &[PLAINS; 6]);

/// A click at a priority on a card with several ways to use it opens the choice among them
/// over the priority, in the session: a button for each way, and one that goes back.
#[test]
fn a_card_with_several_ways_opens_the_choice_among_them() {
    let mut play = Play::scenario(&SKYDIVER);
    let diver = play.named(THIEVING_SKYDIVER, ZoneName::Hand, Side::YOU)[0];
    let (plain, kicked) = (index(&play, casts(&[])), index(&play, casts(&[0])));
    let priority = play.prompt();
    let ways = format!(
        "mode act: Choose One\n\
         about #{diver}\n\
         {plain}[Cast Thieving Skydiver] {kicked}[Cast Thieving Skydiver with kicker {{X}}] \
         decline[Cancel]\n"
    );
    assert_eq!(play.on(diver).as_deref(), Some(ways.as_str()));
    let prompt = &play.decision().prompt;
    assert_eq!(crate::common::english(&prompt.subtitle), "Choose options.");
    let ShapeBody::Mode { displays, .. } = &prompt.body else {
        panic!("expected two ways");
    };
    assert_eq!(displays[0].button, option(plain));
    assert!(displays[0].captions.is_empty());
    assert_eq!(displays[1].button, option(kicked));
    let caption = &displays[1].captions[0];
    assert_eq!(crate::common::english(&caption.heading), "Cast With");
    let cost = caption.casting.as_ref().unwrap();
    assert_eq!(cost.kind, CastingName::Kicker);
    assert_eq!(cost.mana, "{X}");
    // The choice takes every click while it is open: the card again and a button it does not
    // have change nothing.
    assert_eq!(play.on(diver).as_deref(), Some(ways.as_str()));
    assert_eq!(play.press(ButtonId::PassOn).as_deref(), Some(ways.as_str()));
    // The game holds it: a view drawn again shows the choice as the click left it.
    let redrawn = play.game.set_stops(StopsSetting::SMART).unwrap();
    play.view = redrawn;
    assert_eq!(play.prompt(), ways);
    // Its cancel button goes back to the priority.
    assert_eq!(
        play.press(ButtonId::Decline).as_deref(),
        Some(priority.as_str())
    );
    // A way's button answers the priority with it, as picking that candidate does.
    let mut picked = Play::scenario(&SKYDIVER);
    picked.view = picked.game.set_stops(StopsSetting::SMART).unwrap();
    picked.choose(casts(&[]));
    play.on(diver);
    assert_eq!(play.press(option(plain)), None);
    assert_eq!(play.game.state(), picked.game.state());
    assert_eq!(play.game.replay().log, picked.game.replay().log);
    assert_eq!(
        play.named(THIEVING_SKYDIVER, ZoneName::Battlefield, Side::YOU)
            .len(),
        1
    );
}

/// The human's main phase with a Teferi, Time Raveler at 1 loyalty, whose −3 it cannot pay,
/// and an opponent's creature for the −3 to return.
const WALKER: Scenario = Scenario::new("walker low")
    .at(3, P0, TurnStep::PrecombatMain)
    .permanents(
        P0,
        &[Permanent::new(TEFERI_TIME_RAVELER).counters(CounterKind::Loyalty, 1)],
    )
    .permanents(P1, &[Permanent::new(SNAPCASTER_MAGE)])
    .library(P0, &[PLAINS; 6])
    .library(P1, &[PLAINS; 6]);

/// A click on a planeswalker whose loyalty pays only its +1 opens the choice among its
/// abilities all the same, the −3 it cannot activate shown in the card's order and never
/// enabled, as Arena's "Choose One" dims it (`2VW6ZzmS8U4 6:24.5`). A press of the −3 does
/// nothing; the +1 activates.
#[test]
fn a_planeswalker_shows_the_abilities_it_cannot_use() {
    let mut play = Play::scenario(&WALKER);
    let teferi = play.named(TEFERI_TIME_RAVELER, ZoneName::Battlefield, Side::YOU)[0];
    let plus = index(&play, |c| matches!(c, Candidate::Activate { .. }));
    let ways = format!(
        "mode act: Choose One\n\
         about #{teferi}\n\
         {plus}[Teferi, Time Raveler: +1] ability1(Teferi, Time Raveler: \u{2212}3) \
         decline[Cancel]\n"
    );
    assert_eq!(play.on(teferi).as_deref(), Some(ways.as_str()));
    assert_eq!(
        play.press(ButtonId::Ability { nth: 1 }).as_deref(),
        Some(ways.as_str())
    );
    // The +1 answers the priority with its activation, as picking that candidate does.
    let mut picked = Play::scenario(&WALKER);
    picked.choose(|c| matches!(c, Candidate::Activate { .. }));
    assert_eq!(play.press(option(plus)), None);
    assert_eq!(play.game.replay().log, picked.game.replay().log);
}

/// The opponent's main phase with Troll of Khazad-dûm in hand and one Island to pay
/// Swampcycling {1}; the creature cannot be cast on the opponent's turn or with one mana.
const TROLL_CYCLE_THEIRS: Scenario = Scenario::new("troll cycle theirs")
    .at(2, P1, TurnStep::PrecombatMain)
    .hand(P0, &[TROLL_OF_KHAZAD_DUM])
    .permanents(P0, &[Permanent::new(ISLAND)])
    .library(P0, &[SWAMP, ISLAND, ISLAND, ISLAND, ISLAND, ISLAND])
    .library(P1, &[ISLAND; 6]);

/// A click on a creature with cycling when only its cycling ability is offered still opens
/// Choose One, with its cast face shown dimmed beside the actionable cycling ability
/// (`9-iWvWANENU 42:50.37–42:50.90`). Pressing the dimmed cast face does nothing; pressing
/// the cycling ability activates it.
#[test]
fn a_creature_with_cycling_shows_its_unavailable_cast_face() {
    let mut play = Play::scenario(&TROLL_CYCLE_THEIRS);
    let troll = play.named(TROLL_OF_KHAZAD_DUM, ZoneName::Hand, Side::YOU)[0];
    let cycle = index(&play, |c| matches!(c, Candidate::Activate { .. }));
    let priority = play.prompt();
    let ways = format!(
        "mode act: Choose One\n\
         about #{troll}\n\
         face0(Cast Troll of Khazad-dûm) \
         {cycle}[Troll of Khazad-dûm: {{1}}, Discard this card] \
         decline[Cancel]\n"
    );
    assert_eq!(play.on(troll).as_deref(), Some(ways.as_str()));
    assert_eq!(
        play.press(ButtonId::Face { face: 0 }).as_deref(),
        Some(ways.as_str())
    );
    assert_eq!(
        play.press(ButtonId::Decline).as_deref(),
        Some(priority.as_str())
    );
    let mut picked = Play::scenario(&TROLL_CYCLE_THEIRS);
    picked.choose(|c| matches!(c, Candidate::Activate { .. }));
    play.on(troll);
    assert_eq!(play.press(option(cycle)), None);
    assert_eq!(play.game.replay().log, picked.game.replay().log);
}

/// The opponent's main phase with Remote Isle in hand and two Islands to cycle it, when it
/// cannot be played as a land (`3sEoP_s4DQE 28:16.00`).
const LAND_CYCLE_THEIRS: Scenario = Scenario::new("land cycle theirs")
    .at(2, P1, TurnStep::PrecombatMain)
    .hand(P0, &[REMOTE_ISLE])
    .permanents(P0, &[Permanent::new(ISLAND), Permanent::new(ISLAND)])
    .library(P0, &[ISLAND; 6])
    .library(P1, &[ISLAND; 6]);

/// Your first main phase with Remote Isle in hand and no mana to cycle it (`bJQDi6NIrZA 26:12.50`).
const LAND_PLAY_ONLY: Scenario = Scenario::new("land play only")
    .at(1, P0, TurnStep::PrecombatMain)
    .hand(P0, &[REMOTE_ISLE])
    .library(P0, &[ISLAND; 6])
    .library(P1, &[ISLAND; 6]);

/// A cycling land opens Choose One whether its land play or its cycling ability is the
/// unavailable half, dimming whichever priority does not offer.
#[test]
fn a_cycling_land_shows_its_unavailable_way() {
    let mut play = Play::scenario(&LAND_CYCLE_THEIRS);
    let isle = play.named(REMOTE_ISLE, ZoneName::Hand, Side::YOU)[0];
    let cycle = index(&play, |c| matches!(c, Candidate::Activate { .. }));
    let ways = format!(
        "mode act: Choose One\n\
         about #{isle}\n\
         face0(Play Remote Isle) \
         {cycle}[Remote Isle: {{2}}, Discard this card] \
         decline[Cancel]\n"
    );
    assert_eq!(play.on(isle).as_deref(), Some(ways.as_str()));
    assert_eq!(
        play.press(ButtonId::Face { face: 0 }).as_deref(),
        Some(ways.as_str())
    );

    let mut play = Play::scenario(&LAND_PLAY_ONLY);
    let isle = play.named(REMOTE_ISLE, ZoneName::Hand, Side::YOU)[0];
    let land = index(&play, |c| matches!(c, Candidate::PlayLand { .. }));
    let ways = format!(
        "mode act: Choose One\n\
         about #{isle}\n\
         {land}[Play Remote Isle] \
         ability1(Remote Isle: {{2}}, Discard this card) \
         decline[Cancel]\n"
    );
    assert_eq!(play.on(isle).as_deref(), Some(ways.as_str()));
    assert_eq!(
        play.press(ButtonId::Ability { nth: 1 }).as_deref(),
        Some(ways.as_str())
    );
    assert_eq!(play.press(option(land)), None);
}

/// The value of X opens at the least the decision offers, beside Cancel, says the cost each
/// value makes and marks what paying it would tap. A click on a number sets it and the button
/// pays. Its answer continues the cast, so one undo takes back both.
#[test]
fn an_x_is_set_and_then_paid() {
    let mut play = Play::scenario(&SKYDIVER);
    let diver = play.named(THIEVING_SKYDIVER, ZoneName::Hand, Side::YOU)[0];
    let islands = play.named(ISLAND, ZoneName::Battlefield, Side::YOU);
    let kicked = index(&play, casts(&[0]));
    let from = play.game.replay().log.len();
    play.on(diver);
    assert_eq!(play.press(option(kicked)), None, "the kicked cast is begun");
    // Two Islands pay for the Skydiver, so X is one or two. The engine's payment of an X of
    // one leaves an Island: which, the decision's candidate says.
    let three = play.decision().candidates[0].payments[0].taps.clone();
    assert_eq!(three.len(), 3);
    let one = format!(
        "number x: Select a value for X.\n\
         number 1 of 1 2 ({{2}}{{U}})\n\
         suggested {}\n\
         confirm[Pay | X = 1]* cancel[Cancel]\n",
        cards(&three),
    );
    assert_eq!(play.prompt(), one);
    let two = format!(
        "number x: Select a value for X.\n\
         number 2 of 1 2 ({{3}}{{U}})\n\
         suggested {}\n\
         confirm[Pay | X = 2]* cancel[Cancel]\n",
        cards(&islands),
    );
    let set = |n: u8| Click::Number {
        n: u64::from(n),
        on: None,
    };
    assert_eq!(play.click(set(2)).as_deref(), Some(two.as_str()));
    // A number the decision does not offer, and the one already set, change nothing.
    assert_eq!(play.click(set(3)).as_deref(), Some(two.as_str()));
    assert_eq!(play.click(set(2)).as_deref(), Some(two.as_str()));
    assert_eq!(play.click(set(1)).as_deref(), Some(one.as_str()));
    assert_eq!(play.click(set(2)).as_deref(), Some(two.as_str()));

    // The button pays: the Skydiver enters kicked for two and takes the Mana Crypt, as the
    // cast and its X picked one after the other do.
    let mut picked = Play::scenario(&SKYDIVER);
    picked.choose(casts(&[0]));
    picked.follow(|c| *c == Candidate::Number { n: 2 });
    assert_eq!(play.press(ButtonId::Confirm), None);
    assert_eq!(play.game.state(), picked.game.state());
    assert_eq!(play.game.replay().log, picked.game.replay().log);
    assert_eq!(
        choices(&play, from)[..2],
        [(SavedKind::Priority, false), (SavedKind::X, true)]
    );
    assert_eq!(
        play.named(MANA_CRYPT, ZoneName::Battlefield, Side::YOU)
            .len(),
        1
    );
    // One undo takes back the cast with its X.
    play.view = play.game.undo().unwrap();
    assert_eq!(
        play.named(THIEVING_SKYDIVER, ZoneName::Hand, Side::YOU),
        [diver]
    );
    assert!(play.decision().prompt.is(Purpose::Priority));
}

/// The human's turn with Malcolm, Alluring Scoundrel, a hit from casting what it discards,
/// and an Elite Spellbinder to draw.
const MALCOLM: Scenario = Scenario::new("cast offer")
    .at(3, P0, TurnStep::PrecombatMain)
    .permanents(
        P0,
        &[Permanent::new(MALCOLM_ALLURING_SCOUNDREL).counters(CounterKind::Chorus, 3)],
    )
    .library(P0, &[ELITE_SPELLBINDER, PLAINS, PLAINS, PLAINS])
    .library(P1, &[PLAINS; 6]);

/// Attacks with Malcolm, to the offer of the Elite Spellbinder its trigger drew and
/// discarded.
fn offered() -> Play {
    let mut play = Play::scenario(&MALCOLM);
    while !play.decision().prompt.is(Purpose::CastOffer) {
        let attacks = |c: &Candidate| matches!(c, Candidate::Attack { .. });
        match play.decision().kind {
            Kind::Attacker
                if play
                    .decision()
                    .candidates
                    .iter()
                    .any(|c| attacks(&c.option)) =>
            {
                play.choose(attacks);
            }
            Kind::Attacker => play.choose(|c| *c == Candidate::Done),
            _ => play.choose(|c| *c == Candidate::Pass),
        }
    }
    play
}

/// A card offered to cast is two buttons about it: the pass declines, and the cast is put
/// forward.
#[test]
fn a_card_offered_to_cast_is_cast_or_declined() {
    let mut play = offered();
    let binder = play.named(ELITE_SPELLBINDER, ZoneName::Graveyard, Side::YOU)[0];
    let (pass, cast) = (
        index(&play, |c| *c == Candidate::Pass),
        index(&play, casts(&[])),
    );
    let open = format!(
        "mode cast-offer: Select Card to Cast\n\
         about #{binder}\n\
         {pass}[Decline] {cast}[Cast]*\n"
    );
    assert_eq!(play.prompt(), open);
    assert_eq!(play.on(binder).as_deref(), Some(open.as_str()));
    let mut picked = offered();
    picked.choose(casts(&[]));
    assert_eq!(play.press(option(cast)), None);
    assert_eq!(play.game.state(), picked.game.state());
    assert_eq!(play.game.replay().log, picked.game.replay().log);
    assert!(
        play.named(ELITE_SPELLBINDER, ZoneName::Graveyard, Side::YOU)
            .is_empty(),
        "it was cast"
    );

    // Declining leaves it in the graveyard, as the pass does.
    let mut play = offered();
    let mut picked = offered();
    picked.choose(|c| *c == Candidate::Pass);
    assert_eq!(play.press(option(pass)), None);
    assert_eq!(play.game.state(), picked.game.state());
    assert_eq!(
        play.named(ELITE_SPELLBINDER, ZoneName::Graveyard, Side::YOU)
            .len(),
        1
    );
}

/// A game of Islands and Counterspells from `seed`, at the human's first decision.
fn dealt(seed: u64) -> Play {
    let deck = vec![(30, ISLAND.to_owned()), (30, COUNTERSPELL.to_owned())];
    Play::seeded(&StartGame {
        format: vellum_session::Format::CONSTRUCTED,
        seed,
        decks: vec![deck.clone(), deck],
        human: Some(Seat::P0),
        agents: StartGame::others(2, Some(Seat::P0), "random"),
        stops: StopsSetting::SMART,
        sideboards: Vec::new(),
    })
}

/// The opening's two choices are a button for each answer: who plays first, asked of the
/// winner of the flip, and whether to keep the hand, over its cards.
#[test]
fn the_opening_is_played_by_its_buttons() {
    // The first seed whose flip the human wins.
    let seed = (0..32)
        .find(|&seed| dealt(seed).decision().prompt.is(Purpose::PlayOrDraw))
        .expect("a flip the human wins");
    let mut play = dealt(seed);
    assert_eq!(
        play.prompt(),
        "mode play-or-draw: Play or draw?\n\
         0[Play]* 1[Draw]\n"
    );
    let mut picked = dealt(seed);
    picked.choose(|c| *c == Candidate::Play);
    assert_eq!(play.press(option(0)), None);
    assert_eq!(play.game.state(), picked.game.state());

    let hand: Vec<ObjectId> = (play.view.objects.iter())
        .filter(|o| o.zone == ZoneName::Hand && o.owner == Side::YOU)
        .map(|o| o.slot)
        .collect();
    assert_eq!(hand.len(), 7);
    assert_eq!(play.decision().prompt.about.len(), 7);
    assert_eq!(
        play.prompt(),
        format!(
            "mode mulligan: Keep or mulligan?\n\
             about {}\n\
             0[Keep 7]* 1[Mulligan]\n",
            cards(&play.decision().prompt.about),
        )
    );
    assert_eq!(cards(&play.decision().prompt.about), cards(&hand));
    picked.choose(|c| *c == Candidate::Keep);
    assert_eq!(play.press(option(0)), None);
    assert_eq!(play.game.state(), picked.game.state());
    assert_eq!(play.game.replay().log, picked.game.replay().log);

    // A mulligan is the other button, and the next hand is kept at six.
    let mut play = dealt(seed);
    play.press(option(0));
    assert_eq!(play.press(option(1)), None);
    assert!(play.decision().prompt.is(Purpose::Mulligan));
    assert!(play.prompt().ends_with("0[Keep 6]* 1[Mulligan]\n"));
}

/// A card in the graveyard with both a non-mana printed flashback cost and a granted mana
/// flashback cost opens "Cast With" over "Flashback" with the cost in words for the non-mana
/// way, then asks for its target and its sacrifice cost with Cancel and a counting Submit.
#[test]
fn flashback_with_sacrifice_cost_captions_and_prompts() {
    use vellum_cards::names::{CABAL_THERAPY, DREAD_RETURN, GRIZZLY_BEARS};

    // Dread Return with Snapcaster Mage's granted flashback has two flashback ways.
    const TWO_FLASHBACKS: Scenario = Scenario::new("two flashbacks")
        .at(3, P0, TurnStep::PrecombatMain)
        .hand(P0, &[SNAPCASTER_MAGE])
        .permanents(
            P0,
            &[
                Permanent::new(ISLAND),
                Permanent::new(ISLAND),
                Permanent::new(SWAMP),
                Permanent::new(SWAMP),
                Permanent::new(SWAMP),
                Permanent::new(SWAMP),
                Permanent::new(GRIZZLY_BEARS),
                Permanent::new(GRIZZLY_BEARS),
                Permanent::new(ELITE_SPELLBINDER),
            ],
        )
        .graveyard(P0, &[DREAD_RETURN, CABAL_THERAPY, GRIZZLY_BEARS])
        .library(P0, &[PLAINS; 6])
        .library(P1, &[PLAINS; 6]);

    let mut play = Play::scenario(&TWO_FLASHBACKS);
    let snapcaster = play.named(SNAPCASTER_MAGE, ZoneName::Hand, Side::YOU)[0];
    assert_eq!(play.on(snapcaster), None);
    // Snapcaster's ETB trigger asks for a target instant or sorcery in graveyard.
    let dread = play.named(DREAD_RETURN, ZoneName::Graveyard, Side::YOU)[0];
    assert!(play.decision().prompt.is(Purpose::Target));
    assert_eq!(play.on(dread), None);
    // Snapcaster's ETB trigger resolves automatically (nothing can be cast at instant speed).
    // Now clicking Dread Return opens the two-way cast chooser.
    assert!(play.decision().prompt.is(Purpose::Priority));
    {
        assert!(play.on(dread).is_some());
        let prompt = &play.decision().prompt;
        let ShapeBody::Mode { displays, .. } = &prompt.body else {
            panic!("expected cast chooser for two flashback ways");
        };
        let captions: Vec<_> = displays
            .iter()
            .flat_map(|d| &d.captions)
            .map(|c| {
                (
                    crate::common::english(&c.heading),
                    crate::common::english(&c.name),
                    c.casting.as_ref().map(|cost| cost.mana.clone()),
                )
            })
            .collect();
        assert!(
            captions.contains(&(
                "Cast With".to_owned(),
                "Flashback".to_owned(),
                Some("Sacrifice three creatures".to_owned()),
            )),
            "expected Flashback Sacrifice three creatures caption, got {captions:?}"
        );
        // Pick the non-mana flashback way (0 costs: printed flashback).
        let printed = index(
            &play,
            |c| matches!(c, Candidate::Cast { slot, costs, .. } if *slot == dread && *costs == [0]),
        );
        assert_eq!(play.press(option(printed)), None);
        // Target the creature in graveyard, then sacrifice three creatures.
        assert!(play.decision().prompt.is(Purpose::Target));
        let bear_gy = play.named(GRIZZLY_BEARS, ZoneName::Graveyard, Side::YOU)[0];
        assert_eq!(play.on(bear_gy), None);
        assert!(
            play.decision().prompt.is(Purpose::Sacrifice),
            "expected Sacrifice, got {:?} ({})",
            play.decision().prompt.purpose,
            crate::common::english(&play.decision().prompt.title)
        );
        assert_eq!(
            crate::common::english(&play.decision().prompt.title),
            "Sacrifice three creatures."
        );
        let buttons: Vec<_> = play
            .decision()
            .prompt
            .buttons
            .iter()
            .map(|b| crate::common::english(&b.label))
            .collect();
        assert_eq!(buttons, vec!["Cancel", "Submit 0"]);
    }
}

/// Cabal Therapy flashed back from the graveyard asks "Sacrifice a creature." with Cancel and
/// Submit 0 after its target is chosen.
#[test]
fn flashback_therapy_asks_for_a_sacrifice_after_its_target() {
    use vellum_cards::names::{CABAL_THERAPY, GRIZZLY_BEARS};

    const THERAPY_FLASHBACK: Scenario = Scenario::new("therapy flashback")
        .at(3, P0, TurnStep::PrecombatMain)
        .permanents(
            P0,
            &[
                Permanent::new(GRIZZLY_BEARS),
                Permanent::new(SNAPCASTER_MAGE),
            ],
        )
        .graveyard(P0, &[CABAL_THERAPY])
        .library(P0, &[PLAINS; 6])
        .library(P1, &[PLAINS; 6]);
    let mut play = Play::scenario(&THERAPY_FLASHBACK);
    let therapy = play.named(CABAL_THERAPY, ZoneName::Graveyard, Side::YOU)[0];
    assert_eq!(play.on(therapy), None);
    assert!(play.decision().prompt.is(Purpose::Target));
    // Target opponent.
    assert_eq!(
        play.click(Click::On {
            on: vellum_session::script::Subject::Player {
                player: Side::OPPONENT
            }
        }),
        None
    );
    assert!(
        play.decision().prompt.is(Purpose::Sacrifice),
        "expected Sacrifice, got {:?} ({})",
        play.decision().prompt.purpose,
        crate::common::english(&play.decision().prompt.title)
    );
    assert_eq!(
        crate::common::english(&play.decision().prompt.title),
        "Sacrifice a creature."
    );
    let buttons: Vec<_> = play
        .decision()
        .prompt
        .buttons
        .iter()
        .map(|b| crate::common::english(&b.label))
        .collect();
    assert_eq!(buttons, vec!["Cancel", "Submit 0"]);
}

/// A venture into a new dungeon asks "Choose a dungeon", with each dungeon named with how many
/// rooms its venture marker passes through to complete it: one number for a dungeon whose
/// paths are all as long, the fewest and most for one whose paths differ.
#[test]
fn a_dungeon_is_offered_with_the_rooms_to_complete_it() {
    use vellum_cards::names::ACERERAK_THE_ARCHLICH;

    const ACERERAK: Scenario = Scenario::new("Acererak cast with three Swamps")
        .at(1, P0, TurnStep::PrecombatMain)
        .battlefield(P0, &[SWAMP, SWAMP, SWAMP])
        .hand(P0, &[ACERERAK_THE_ARCHLICH])
        .library(P0, &[PLAINS; 6])
        .library(P1, &[PLAINS; 6]);
    let mut play = Play::scenario(&ACERERAK);
    let card = play.named(ACERERAK_THE_ARCHLICH, ZoneName::Hand, Side::YOU)[0];
    play.on(card);
    for _ in 0..4 {
        if play.decision().prompt.purpose == Purpose::Dungeon {
            break;
        }
        play.press(ButtonId::Confirm);
    }
    let prompt = &play.decision().prompt;
    assert_eq!(crate::common::english(&prompt.title), "Choose a dungeon");
    let ShapeBody::Mode {
        selection: Some(selection),
        ..
    } = &prompt.body
    else {
        panic!(
            "the venture should offer its dungeons as modes: {}",
            play.prompt()
        );
    };
    let labels: Vec<String> = (selection.options.iter())
        .map(|option| crate::common::english(&option.label))
        .collect();
    assert_eq!(
        labels,
        [
            "Lost Mine of Phandelver (4 rooms)",
            "Dungeon of the Mad Mage (7 rooms)",
            "Tomb of Annihilation (3–4 rooms)",
        ]
    );
}

/// Kozilek's Command's chooser said its first mode makes tokens with "Sacrifice Kozilek's
/// Command: Add {C}." The token's quoted ability is the token's own, so the label must
/// read "Sacrifice this token: Add {C}." as the Oracle text does.
#[test]
fn a_tokens_quoted_ability_in_a_mode_label_names_the_token() {
    let scenario = Scenario::new("Kozilek's Command offers its modes")
        .battlefield(P0, &[ELDRAZI_TEMPLE; 2])
        .hand(P0, &[KOZILEKS_COMMAND]);
    let mut play = Play::scenario(&scenario);
    let card = play.named(KOZILEKS_COMMAND, ZoneName::Hand, Side::YOU)[0];
    play.on(card);
    let prompt = &play.decision().prompt;
    let ShapeBody::Mode {
        selection: Some(selection),
        ..
    } = &prompt.body
    else {
        panic!("casting should offer the modes: {}", play.prompt());
    };
    let first = crate::common::english(&selection.options[0].label);
    assert!(
        first.contains("with \"Sacrifice this token: Add {C}.\""),
        "{first}"
    );
}
