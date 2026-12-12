//! What each prompt says on the wire (`DecisionView::prompt`): the question's shape,
//! purpose and words.

use crate::common::english;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use vellum_messages::Msg;

use crate::common::fixtures::{
    ADELINE_ATTACKS_PLANESWALKER, MAP_EXPLORES_NONLAND, OCULUS_EXILES_SIX_CARDS,
    OCULUS_MANIFESTS_DREAD, SPELLBINDER, STOCK_UP, TRINKET_MAGE_FINDS_PORTABLE_HOLE,
};

use scenarios::{
    ICEBERG_BOTTOM, ICEBERG_MANA_SOURCES, ICEBERG_SCRY, METAMORPHOSE_PUT, THUNDERTRAP_TRAINER,
    TRINKET_KNOWN_TOP, WINDS_OVERLOAD, WINDS_SINGLE,
};
use vellum_cards::{CARDS, library, names};
use vellum_engine::card::{ManaCost, Part, Prompt, Purpose, Shape};
use vellum_engine::state::Pending;
use vellum_engine::{Decision, GameTable, Layout, Observation, Scratch, State, view};
use vellum_scenario::{DecisionVisitor, Scenario, visit_with_layout};
use vellum_session::prompt::{Lies, PlaceName, PromptView, shape_name};
use vellum_session::protocol::{CardHandling, DecisionView, Moment, Side, player_view};
use vellum_session::{DecisionId, SessionId, Status, StopsSetting};

mod m6;
mod scenarios;

/// A prompt in one line, as these tests expect it: the decision's kind, then the prompt's
/// shape, purpose and part, its title, its two numbers, its cost, where its cards go, whose
/// cards it shows and where they lie, and how many objects it is about. The numbers, the
/// cost and the places are the engine's `record`, which the wire carries only where a
/// shape's state shows them.
fn line(decision: &DecisionView, record: &Prompt) -> String {
    let PromptView {
        purpose,
        part,
        title,
        count,
        about,
        from,
        ..
    } = &*decision.prompt;
    assert_eq!(
        count.unwrap_or(0),
        record.count,
        "the wire's count is the record's"
    );
    let mut out = format!(
        "{} {} {} {}: {:?} {}/{}",
        name(&decision.kind),
        shape_name(purpose.shape()),
        purpose.name(),
        name(part),
        english(title),
        record.count,
        record.most,
    );
    if record.cost != ManaCost::default() {
        write!(out, " {}", vellum_card::render::mana_text(record.cost)).unwrap();
    }
    for place in record.places.into_iter().filter_map(PlaceName::of) {
        write!(out, " >{}", name(&place)).unwrap();
    }
    if let Some(Lies { player, zone }) = from {
        write!(out, " {}'s {}", name(player), name(zone)).unwrap();
    }
    if !about.is_empty() {
        write!(out, " about {}", about.len()).unwrap();
    }
    out
}

/// A fieldless wire enum's wire name.
fn name<T: serde::Serialize>(value: &T) -> String {
    match serde_json::to_value(value) {
        Ok(serde_json::Value::String(name)) => name,
        _ => unreachable!("only fieldless enums are named this way"),
    }
}

/// Every decision the scenarios reach, as its seat receives it.
fn decisions(scenarios: &[Scenario]) -> Vec<DecisionView> {
    asked_in(scenarios)
        .into_iter()
        .map(|(view, _)| view)
        .collect()
}

/// Every decision the scenarios reach, with the engine's record of its prompt.
fn asked_in(scenarios: &[Scenario]) -> Vec<(DecisionView, Prompt)> {
    let mut seen = Vec::new();
    for scenario in scenarios {
        visit_with_layout(&CARDS, scenario, &mut CollectPrompts(&mut seen))
            .unwrap_or_else(|e| panic!("{e}"));
    }
    seen
}

struct CollectPrompts<'a>(&'a mut Vec<(DecisionView, Prompt)>);

impl DecisionVisitor for CollectPrompts<'_> {
    fn decision<L: Layout>(&mut self, t: &GameTable, s: &State<L>, d: &Decision<L>) {
        let mut x = Scratch::new();
        // A paused resolution's entry is still on top of the committed stack.
        let resolving = matches!(s.pending(), Pending::Resolving(_))
            .then(|| s.stack().last())
            .flatten();
        let id = DecisionId {
            session: SessionId(1),
            seq: 1,
        };
        let v = player_view(
            t,
            Observation::new(view(s, t, &mut x), d.decider),
            Moment::Deciding(id, d, resolving),
            StopsSetting::SMART,
            &[],
        );
        let Status::Deciding { decision } = v.status else {
            panic!("no decision is open");
        };
        self.0.push((decision, d.prompt));
    }
}

/// The distinct prompts of `purposes` that these scenarios reach, in the order they first
/// come, each in one [`line`].
fn asks(scenarios: &[Scenario], purposes: &[Purpose]) -> Vec<String> {
    let mut seen = Vec::new();
    for (decision, record) in asked_in(scenarios) {
        let asked = line(&decision, &record);
        if purposes.iter().any(|&p| decision.prompt.is(p)) && !seen.contains(&asked) {
            seen.push(asked);
        }
    }
    seen
}

#[test]
fn a_token_awaiting_its_attack_target_is_public_from_both_seats() {
    let mut checked = false;
    vellum_scenario::visit(&CARDS, ADELINE_ATTACKS_PLANESWALKER, |t, s, d| {
        if d.prompt.purpose != Purpose::Attack || d.prompt.part != Part::Aim {
            return;
        }
        let attackers = d.about;
        let mut x = Scratch::new();
        let shown = view(s, t, &mut x);
        let resolving = matches!(s.pending(), Pending::Resolving(_))
            .then(|| s.stack().last())
            .flatten();
        if resolving.is_none() {
            return;
        }
        let id = DecisionId {
            session: SessionId(1),
            seq: 1,
        };
        let controller = player_view(
            t,
            Observation::new(shown, d.decider),
            Moment::Deciding(id, d, resolving),
            StopsSetting::SMART,
            &[],
        );
        let observer = player_view(
            t,
            Observation::new(shown, shown.next_player(d.player)),
            Moment::Thinking {
                resolving,
                decision: Some(d),
            },
            StopsSetting::SMART,
            &[],
        );
        let Status::Deciding { decision } = controller.status else {
            panic!("the attack target is open");
        };
        assert_eq!(
            line(&decision, &d.prompt),
            "attackTarget declare attack aim: \"Choose attack target\" 0/0 \
             you's battlefield about 1"
        );
        let slots = decision.prompt.about.clone();
        assert_eq!(slots.len(), 1);
        assert_eq!(observer.status, Status::Thinking);
        assert_eq!(observer.pending_attackers, Some(slots.clone()));
        assert_eq!(controller.pending_attackers, Some(slots.clone()));
        assert_eq!(attackers.count() as usize, slots.len());
        assert!(
            observer
                .objects
                .iter()
                .any(|o| { o.slot == slots[0] && o.name.as_deref() == Some("Human Token") })
        );
        checked = true;
    })
    .unwrap();
    assert!(checked, "Adeline reached the Human's attack target");
}

#[test]
fn stock_up_observer_sees_the_group_size_without_seeing_its_cards_or_choices() {
    let mut checked = false;
    vellum_scenario::visit(&CARDS, STOCK_UP, |t, s, d| {
        if (d.prompt.purpose, d.prompt.part, d.prompt.most) != (Purpose::Arrange, Part::First, 2) {
            return;
        }
        let mut x = Scratch::new();
        let shown = view(s, t, &mut x);
        let resolving = s.stack().last();
        let id = DecisionId {
            session: SessionId(1),
            seq: 1,
        };
        let controller = player_view(
            t,
            Observation::new(shown, d.decider),
            Moment::Deciding(id, d, resolving),
            StopsSetting::SMART,
            &[],
        );
        let observer = player_view(
            t,
            Observation::new(shown, shown.next_player(d.player)),
            Moment::Thinking {
                resolving,
                decision: Some(d),
            },
            StopsSetting::SMART,
            &[],
        );
        assert!(controller.handling.is_none());
        assert_eq!(observer.status, Status::Thinking);
        assert_eq!(
            observer.handling,
            Some(CardHandling::Library {
                side: Side::OPPONENT,
                count: Some(5),
                scry: None,
            }),
        );
        for slot in observer
            .players
            .at(Side::OPPONENT)
            .library
            .iter()
            .rev()
            .take(5)
        {
            let object = |objects: &[vellum_session::protocol::ObjectView]| {
                objects
                    .iter()
                    .find(|o| o.slot == *slot)
                    .unwrap()
                    .name
                    .clone()
            };
            assert!(object(&controller.objects).is_some());
            assert!(object(&observer.objects).is_none());
        }
        checked = true;
    })
    .unwrap();
    assert!(checked, "Stock Up reached the first selection");
}

#[test]
fn aangs_iceberg_waterbends_its_cost_then_scries_two() {
    assert_eq!(
        asks(
            &[ICEBERG_BOTTOM, ICEBERG_SCRY, ICEBERG_MANA_SOURCES],
            &[Purpose::Waterbend, Purpose::Scry]
        ),
        [
            "manaPayment pay waterbend pick: \"Tap permanents to Waterbend\" 0/0 {3} \
             you's battlefield",
            // A card for the bottom, of the two and then of the one left; then the top's order.
            "chooseUpTo split scry first: \"Scry\" 2/2 >bottom >top you's library",
            "chooseUpTo split scry first: \"Scry\" 2/1 >bottom >top you's library",
            "chooseObject split scry second: \"Scry\" 2/0 >bottom >top you's library",
            // The mana-source scenario can continue after its first bender.
            "manaPayment pay waterbend pick: \"Tap permanents to Waterbend\" 0/0 {2} \
             you's battlefield",
        ]
    );
}

#[test]
fn thundertrap_trainer_looks_at_the_top_four_for_a_card_to_take() {
    assert_eq!(
        asks(&[THUNDERTRAP_TRAINER], &[Purpose::Look]),
        [
            // A private look is headed "Choose One" over "Reveal a noncreature, nonland
            // card?"; the pick after a yes names what the card's filter takes.
            "yesNo pick look whether: \"Choose One\" 4/1 >hand you's library about 2",
            "chooseObject pick look pick: \"Put a noncreature, nonland card into your hand.\" 4/1 \
             >hand you's library about 2",
        ]
    );
    let look = decisions(&[THUNDERTRAP_TRAINER])
        .into_iter()
        .find(|d| d.prompt.is(Purpose::Look))
        .unwrap();
    assert_eq!(look.prompt.words.confirm, Msg::prompt_submit());
    assert_eq!(
        crate::common::english(&look.prompt.words.decline),
        "Decline"
    );
}

#[test]
fn elite_spellbinder_looks_at_the_opponents_hand_for_a_card_to_exile() {
    let asked = asks(&[*SPELLBINDER], &[Purpose::Look]);
    assert!(!asked.is_empty());
    for look in &asked {
        // A hand is looked at whole: the prompt counts no cards. Arena's words name the
        // card's filter, "Exile a nonland card?" (`qF4GF-vfc8Y 30:13.0`).
        let rest = look
            .strip_prefix("yesNo pick look whether: \"Exile a nonland card?\"")
            .or_else(|| look.strip_prefix("chooseObject pick look pick: \"Exile a nonland card.\""))
            .unwrap_or_else(|| panic!("{look}"));
        let about = rest
            .strip_prefix(" 0/1 >exile opponent's hand about ")
            .unwrap_or_else(|| panic!("{look}"));
        assert!(about.parse::<usize>().is_ok_and(|n| n > 0), "{look}");
    }
    let look = decisions(&[*SPELLBINDER])
        .into_iter()
        .find(|d| d.prompt.is(Purpose::Look))
        .unwrap();
    assert_eq!(look.prompt.words.confirm, Msg::prompt_submit());
    assert_eq!(
        crate::common::english(&look.prompt.words.decline),
        "Decline"
    );
}

#[test]
fn jace_fateseals_and_puts_two_cards_back() {
    let scenarios: Vec<_> = library::actions::fateseal::SCENARIOS
        .iter()
        .chain(library::actions::fateseal::TOP_OR_BOTTOM)
        .chain(library::library::PUT_BACK_IN_ORDER)
        .chain(library::library::PUT_BACK)
        .copied()
        .collect();
    assert_eq!(
        asks(&scenarios, &[Purpose::Fateseal, Purpose::PutBack]),
        [
            "yesNo yesNo fateseal pick: \"Top of Library\" 1/0 >bottom >top \
             opponent's library about 1",
            "yesNo yesNo fateseal pick: \"Top of Library\" 1/0 >bottom >top \
             you's library about 1",
            "chooseObject split put-back first: \"Put two cards on top.\" 0/2 >onTop you's hand",
            "chooseObject split put-back first: \"Put a card on top.\" 0/1 >onTop you's hand",
        ]
    );
}

#[test]
fn a_maps_explore_asks_whether_the_revealed_card_goes_to_the_graveyard() {
    assert_eq!(
        asks(&[*MAP_EXPLORES_NONLAND], &[Purpose::Explore]),
        ["yesNo yesNo explore pick: \"Explore\" 1/0 >graveyard >top you's library about 1"]
    );
    let explore = decisions(&[*MAP_EXPLORES_NONLAND])
        .into_iter()
        .find(|d| d.prompt.is(Purpose::Explore))
        .unwrap();
    assert_eq!(
        crate::common::english(&explore.prompt.words.yes),
        "Graveyard"
    );
    assert_eq!(crate::common::english(&explore.prompt.words.no), "Library");
}

#[test]
fn time_spiral_untaps_up_to_six_lands() {
    use vellum_engine::DecisionKind;
    use vellum_scenario::{Action, P0, P1, Pick};

    const SCENARIO: Scenario = Scenario::new("Time Spiral offers to untap lands after the shuffle")
        .battlefield(P0, &[names::ISLAND; 6])
        .hand(P0, &[names::TIME_SPIRAL])
        .library(P0, &[names::ISLAND; 7])
        .library(P1, &[names::PLAINS; 7])
        .actions(&[
            Action::cast(P0, names::TIME_SPIRAL),
            Action::answer(P0, DecisionKind::ChooseUpTo, Pick::Done),
        ]);
    let (decision, record) = asked_in(&[SCENARIO])
        .into_iter()
        .find(|(decision, _)| decision.prompt.is(Purpose::Untap))
        .expect("Time Spiral offers to untap lands");
    assert_eq!(
        line(&decision, &record),
        "chooseUpTo pick untap pick: \"Untap up to six lands.\" 0/6 you's battlefield"
    );
}

#[test]
fn ponder_asks_whether_to_shuffle() {
    use vellum_scenario::prelude::{ME, P0, P1, Resolve};

    const SCENARIO: Scenario = Scenario::new("Ponder offers to shuffle")
        .hand(P0, &[names::PONDER])
        .battlefield(P0, &[names::ISLAND])
        .library(P0, &[names::PLAINS, names::SWAMP, names::FOREST])
        .library(P1, &[names::ISLAND])
        .actions(&[
            ME.casts(names::PONDER),
            Resolve,
            ME.picks(names::FOREST),
            ME.picks(names::SWAMP),
            ME.no(),
        ]);
    let decision = decisions(&[SCENARIO])
        .into_iter()
        .find(|decision| decision.prompt.is(Purpose::MayShuffle))
        .expect("Ponder offers to shuffle");
    assert_eq!(crate::common::english(&decision.prompt.title), "Shuffle?");
    assert_eq!(
        crate::common::english(&decision.prompt.words.yes),
        "Take Action"
    );
    assert_eq!(crate::common::english(&decision.prompt.words.no), "Decline");
}

#[test]
fn trinket_mage_may_search_for_up_to_one_card() {
    assert_eq!(
        asks(
            &[*TRINKET_MAGE_FINDS_PORTABLE_HOLE, TRINKET_KNOWN_TOP],
            &[Purpose::MaySearch, Purpose::Search, Purpose::Fateseal]
        ),
        [
            "yesNo yesNo may-search pick: \"Search your library for an artifact card with mana \
             value 1 or less?\" 0/0",
            "chooseUpTo pick search pick: \"Choose Up To One\" 0/1 you's library",
            // The known-top search scenario first uses Jace to look at that card.
            "yesNo yesNo fateseal pick: \"Top of Library\" 1/0 >bottom >top \
             you's library about 1",
        ]
    );
}

#[test]
fn winds_of_abandon_searches_for_a_land_per_creature_exiled() {
    assert_eq!(
        asks(&[WINDS_SINGLE, WINDS_OVERLOAD], &[Purpose::Search]),
        [
            // Each creature's controller searches their own library.
            "chooseUpTo pick search pick: \"Choose Up To One\" 0/1 you's library",
            "chooseUpTo pick search pick: \"Search for a basic land card.\" 0/2 you's library",
        ]
    );
}

#[test]
fn mana_tithe_asks_its_target_to_pay_one() {
    assert_eq!(
        asks(
            library::actions::counter::UNLESS_PAID,
            &[Purpose::UnlessPays]
        ),
        ["yesNo yesNo unless-pays pick: \"Pay {1}.\" 0/0 {1}"]
    );
    let pays = decisions(library::actions::counter::UNLESS_PAID)
        .into_iter()
        .find(|d| d.prompt.is(Purpose::UnlessPays))
        .unwrap();
    assert_eq!(crate::common::english(&pays.prompt.words.yes), "Auto Pay");
    assert_eq!(crate::common::english(&pays.prompt.words.no), "Decline");
}

#[test]
fn abhorrent_oculus_asks_for_graveyard_cards_then_a_card_to_manifest() {
    let asked = asks(
        &[*OCULUS_EXILES_SIX_CARDS, *OCULUS_MANIFESTS_DREAD],
        &[Purpose::ExileCost, Purpose::ManifestDread],
    );
    // Six cards from the graveyard, one pick at a time, the count falling; the graveyard's
    // are laid out under the centered heading and instruction.
    assert_eq!(
        asked[0],
        "chooseObject pick exile-cost pick: \"Choose 6\" 0/6 you's graveyard"
    );
    let exile = decisions(&[*OCULUS_EXILES_SIX_CARDS])
        .into_iter()
        .find(|d| d.prompt.is(Purpose::ExileCost))
        .unwrap();
    assert_eq!(
        crate::common::english(&exile.prompt.subtitle),
        "Exile six cards."
    );
    assert_eq!(
        asked.last().map(String::as_str),
        Some(
            "chooseObject pick manifest-dread pick: \"Manifest one of them.\" 2/1 \
             >battlefield >graveyard you's library"
        )
    );
}

#[test]
fn a_subgame_mulligan_prompt_counts_the_subgame_hand() {
    use vellum_engine::DecisionKind;
    use vellum_scenario::{Action, P0, P1, Pick};
    use vellum_session::protocol::Candidate;

    const SCENARIO: Scenario = Scenario::new("Shahrazad offers to keep each subgame hand")
        .hand(P0, &[names::SHAHRAZAD])
        .battlefield(P0, &[names::PLAINS; 2])
        .library(P0, &[names::PLAINS; 8])
        .library(P1, &[names::MOUNTAIN; 3])
        .actions(&[
            Action::cast(P0, names::SHAHRAZAD),
            Action::Resolve,
            Action::answer(P1, DecisionKind::KeepOrMulligan, Pick::Keep),
            Action::answer(P0, DecisionKind::KeepOrMulligan, Pick::Keep),
        ]);

    let keep_labels: Vec<_> = decisions(&[SCENARIO])
        .into_iter()
        .filter(|decision| decision.prompt.is(Purpose::Mulligan))
        .flat_map(|decision| decision.candidates)
        .filter(|candidate| candidate.option == Candidate::Keep)
        .map(|candidate| english(&candidate.label))
        .collect();
    assert_eq!(keep_labels, ["Keep 3", "Keep 7"]);
}

/// Every prompt the cards' scenarios reach is sent whole, whatever card asks it and whatever
/// it is for: the shape its purpose fixes, and a title with every hole filled. Prompts that
/// carry progress from the rules already have a body in a position view.
#[test]
fn every_prompt_the_scenarios_reach_is_sent_with_its_shape_and_a_whole_title() {
    let shapes: BTreeMap<&str, &str> = (Purpose::ALL.iter())
        .map(|purpose| (purpose.name(), shape_name(purpose.shape())))
        .collect();
    let mut reached = BTreeSet::new();
    for &(card, scenarios) in vellum_cards::scenarios() {
        for decision in decisions(scenarios) {
            let prompt = *decision.prompt;
            let purpose = prompt.purpose.name();
            // The session has yet to add the revision, marks and buttons. The rules
            // supply the picks already announced for modes and damage division, and the
            // session lists a venture's rooms, learn's choices and the alternatives of a
            // "blight 2 or pay {1}" cost in the modes' chooser.
            assert_eq!(prompt.revision, 0, "{card}: {purpose}");
            assert!(
                prompt.marks.is_empty() && prompt.buttons.is_empty(),
                "{card}: {purpose}"
            );
            let body_shape = match prompt.purpose {
                Purpose::Modes
                | Purpose::Room
                | Purpose::Dungeon
                | Purpose::Learn
                | Purpose::CostChoice => Some(Shape::Mode),
                Purpose::DivideDamage => Some(Shape::Divide),
                _ => None,
            };
            assert_eq!(prompt.body.shape(), body_shape, "{card}: {purpose}");
            assert_eq!(
                Some(&shape_name(prompt.shape())),
                shapes.get(purpose),
                "{card}: {purpose}"
            );
            let title = &english(&prompt.title);
            assert_eq!(
                title.is_empty(),
                matches!(prompt.purpose, Purpose::Priority | Purpose::ManaColor),
                "{card}: {purpose}"
            );
            // A hole left unfilled is a lowercase word in braces; a mana symbol is not.
            let unfilled = (title.split('{').skip(1))
                .any(|rest| rest.starts_with(|c: char| c.is_ascii_lowercase()));
            assert!(!unfilled, "{card}: {purpose} is titled {title:?}");
            reached.insert(purpose);
        }
    }
    // The scenarios reach a prompt of every shape but the one no card asks yet.
    for &shape in Shape::ALL {
        let asked = shape != Shape::Divide;
        let seen = (Purpose::ALL.iter())
            .any(|purpose| purpose.shape() == shape && reached.contains(purpose.name()));
        assert!(seen || !asked, "no scenario reaches a prompt of {shape:?}");
    }
}

#[test]
fn the_observer_does_not_see_handling_for_a_graveyard_exile_cost() {
    use vellum_engine::{Choice, DecisionKind, Zone};
    use vellum_scenario::{Action, P0, Permanent};

    const SCENARIO: Scenario =
        Scenario::new("Oculus paid from the graveyard with a card still in hand")
            .permanents(P0, &[Permanent::new(names::ISLAND); 3])
            .hand(P0, &[names::ABHORRENT_OCULUS, names::ISLAND])
            .graveyard(
                P0,
                &[
                    names::COUNTERSPELL,
                    names::MANA_DRAIN,
                    names::STOCK_UP,
                    names::REPRIEVE,
                    names::OUST,
                    names::THIRST_FOR_DISCOVERY,
                    names::PLAINS,
                ],
            )
            .actions(&[
                Action::cast(P0, names::ABHORRENT_OCULUS),
                Action::choose(P0, DecisionKind::ChooseObject, names::THIRST_FOR_DISCOVERY),
            ]);
    let mut checked = false;
    vellum_scenario::visit(&CARDS, &SCENARIO, |t, s, d| {
        let in_graveyard = |slot| s.object(slot).zone() == Zone::Graveyard;
        if d.prompt.purpose != Purpose::ExileCost
            || !d.candidates.object(Choice(0)).is_some_and(in_graveyard)
        {
            return;
        }
        let mut scratch = Scratch::new();
        let observer = player_view(
            t,
            Observation::new(view(s, t, &mut scratch), s.next_player(d.player)),
            Moment::Thinking {
                resolving: None,
                decision: Some(d),
            },
            StopsSetting::SMART,
            &[],
        );
        assert!(observer.handling.is_none());
        checked = true;
    })
    .unwrap();
    assert!(checked, "Oculus reached the graveyard exile payment");
}

/// Metamorphose's controller may put a permanent card from their hand onto the battlefield,
/// a pick that may end with none. Its title is the sentence as a question over Decline, as
/// Arena's Show and Tell asks "Put an artifact, creature, enchantment, or land card onto the
/// battlefield?" (`sybcO8S7x6A 26:33.5`): the question form once came only with a yes or no
/// asked first, and this pick read "Put one of them onto the battlefield.".
#[test]
fn a_look_that_may_take_nothing_is_titled_as_a_question() {
    let titles: BTreeSet<String> = decisions(&[METAMORPHOSE_PUT])
        .into_iter()
        .filter(|d| d.prompt.is(Purpose::Look))
        .map(|d| english(&d.prompt.title))
        .collect();
    assert_eq!(
        titles,
        BTreeSet::from([
            "Put an artifact, creature, enchantment, or land card onto the battlefield?".to_owned()
        ])
    );
}
