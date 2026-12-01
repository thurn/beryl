use std::collections::BTreeSet;

use beryl_engine::Zone;
use beryl_engine::card::{Part, Place, Prompt, Purpose, Shape};

use super::{
    AIMED, Holes, OWN_TARGET, PassLeads, Wording, cancel_word, end_words, mode_subtitle,
    pass_words, pile_word, wording,
};
use crate::protocol::Step;

/// The holes a template may have.
const HOLES: [&str; 11] = [
    "count",
    "most",
    "most:words",
    "cost",
    "source",
    "name",
    "what",
    "from",
    "picked",
    "of",
    "s",
];

const PARTS: [Part; 8] = [
    Part::Pick,
    Part::Whether,
    Part::Instead,
    Part::Count,
    Part::First,
    Part::Second,
    Part::Aim,
    Part::Plan,
];
const PLACES: [Place; 8] = [
    Place::None,
    Place::Top,
    Place::OnTop,
    Place::Bottom,
    Place::Hand,
    Place::Graveyard,
    Place::Exile,
    Place::Battlefield,
];
const ZONES: [Option<Zone>; 4] = [
    None,
    Some(Zone::Library),
    Some(Zone::Hand),
    Some(Zone::Graveyard),
];

/// Every way the table words `purpose`.
fn entries(purpose: Purpose) -> impl Iterator<Item = Wording> {
    PARTS.into_iter().flat_map(move |part| {
        PLACES.into_iter().flat_map(move |place| {
            ZONES.into_iter().flat_map(move |zone| {
                (0..=3).map(move |most| {
                    let prompt = Prompt::new(purpose)
                        .part(part)
                        .places(place, Place::None)
                        .most(most);
                    wording(&prompt, zone)
                })
            })
        })
    })
}

fn templates(w: &Wording) -> [&'static str; 9] {
    [
        w.title, w.subtitle, w.unnamed, w.confirm, w.counted, w.decline, w.yes, w.no, w.auto,
    ]
}

/// The holes of `template`, mana symbols aside.
fn holes(template: &str) -> Vec<&str> {
    let mut found = Vec::new();
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        let close = rest[open..].find('}').expect("a hole closes") + open;
        let hole = &rest[open + 1..close];
        if hole != "0" {
            found.push(hole);
        }
        rest = &rest[close + 1..];
    }
    found
}

#[test]
fn a_template_has_only_the_holes_the_table_fills() {
    for &purpose in Purpose::ALL {
        for entry in entries(purpose) {
            for template in templates(&entry) {
                for hole in holes(template) {
                    assert!(HOLES.contains(&hole), "{purpose:?}: {template:?}");
                }
            }
        }
    }
}

/// The table has words for every purpose and for each button its shape shows, in every way
/// it words the purpose.
#[test]
fn every_purpose_and_button_has_words() {
    for &purpose in Purpose::ALL {
        assert!(!cancel_word(purpose).is_empty(), "{purpose:?}");
        for entry in entries(purpose) {
            // The priority uses its turn button. The mana wheel uses symbols alone.
            assert_eq!(
                entry.title.is_empty(),
                matches!(purpose, Purpose::Priority | Purpose::ManaColor),
                "{purpose:?}"
            );
            let shown: &[(&str, &str)] = match purpose.shape() {
                _ if purpose == Purpose::Priority => &[("decline", entry.decline)],
                _ if purpose == Purpose::ManaColor => &[],
                Shape::Order | Shape::Split | Shape::Number | Shape::Catalog | Shape::Divide => {
                    &[("confirm", entry.confirm)]
                }
                Shape::YesNo => &[("yes", entry.yes), ("no", entry.no)],
                // A mode's buttons are the decision's candidates, worded with them.
                Shape::Mode => &[],
                Shape::Pay => &[("auto", entry.auto)],
                // A pick may offer its end, whatever it is for: the button that takes
                // nothing has words too.
                Shape::Pick | Shape::Declare => &[
                    ("confirm", entry.confirm),
                    ("counted", entry.counted),
                    ("decline", entry.decline),
                ],
            };
            for (button, words) in shown {
                assert!(!words.is_empty(), "{purpose:?} has no words for {button}");
            }
        }
        // An order's two ends are named, and so are a split's at its second part, the one
        // pile left to order on the library; nothing else has ends.
        for (part, place) in PARTS.into_iter().flat_map(|part| PLACES.map(|p| (part, p))) {
            let prompt = Prompt::new(purpose).part(part).places(place, place);
            let library = matches!(place, Place::Top | Place::OnTop | Place::Bottom);
            let ordered = purpose.shape() == Shape::Order
                || (purpose.shape() == Shape::Split
                    && !matches!(purpose, Purpose::Scry | Purpose::Surveil)
                    && part == Part::Second
                    && library);
            assert_eq!(
                end_words(&prompt).is_some_and(|ends| ends.iter().all(|end| !end.is_empty())),
                ordered,
                "{purpose:?} {part:?} {place:?}"
            );
        }
        if purpose.shape() == Shape::Split {
            for place in PLACES {
                // No place has no word, but for the cards that stay where a split found them:
                // the hand cards are put back from.
                let nowhere = place == Place::None && purpose != Purpose::PutBack;
                assert_eq!(
                    pile_word(purpose, place).is_empty(),
                    nowhere,
                    "{purpose:?} {place:?}"
                );
            }
        }
    }
}

/// A title with a hole that may have nothing to fill it has another for then, and a yes
/// always comes with a no.
#[test]
fn a_title_never_comes_out_empty_for_want_of_a_name() {
    let nameless = Holes::default();
    for &purpose in Purpose::ALL {
        for entry in entries(purpose) {
            let named = ["{source}", "{name}", "{cost}", "{what}"]
                .iter()
                .any(|hole| entry.title.contains(hole) || entry.subtitle.contains(hole));
            assert_eq!(named, !entry.unnamed.is_empty(), "{purpose:?}");
            assert_eq!(
                nameless.title(&entry).is_empty(),
                entry.title.is_empty(),
                "{purpose:?}"
            );
            assert_eq!(
                nameless.subtitle(&entry).is_empty(),
                entry.subtitle.is_empty(),
                "{purpose:?}"
            );
            assert_eq!(entry.yes.is_empty(), entry.no.is_empty(), "{purpose:?}");
        }
    }
}

#[test]
fn holes_are_filled_from_the_record_and_the_view() {
    let holes = Holes {
        count: 3,
        most: 2,
        cost: Some("{2}{U}"),
        from: Some(Zone::Graveyard),
        ..Holes::default()
    };
    let fill = |template| holes.fill(template);
    assert_eq!(
        fill("Discard {most:words} cards.").as_deref(),
        Some("Discard two cards.")
    );
    assert_eq!(
        fill("Discard {most} cards.").as_deref(),
        Some("Discard 2 cards.")
    );
    assert_eq!(fill("Pay {cost}.").as_deref(), Some("Pay {2}{U}."));
    assert_eq!(
        fill("Exile that card{from}?").as_deref(),
        Some("Exile that card from your graveyard?")
    );
    // The state's holes stay for whoever holds the state.
    assert_eq!(
        fill("{picked} Attacker{s}").as_deref(),
        Some("{picked} Attacker{s}")
    );
    // A card with no name here leaves its title to the unnamed one, and so does no cost.
    assert_eq!(fill("{source}"), None);
    let pay_life = wording(&Prompt::new(Purpose::PayLife).count(3), None);
    assert_eq!(holes.title(&pay_life), "Pay 3 life?");
    let unless = wording(&Prompt::new(Purpose::UnlessPays), None);
    assert_eq!(holes.title(&unless), "Pay {2}{U}.");
    assert_eq!(Holes::default().title(&unless), "Pay {0}.");
}

#[test]
fn exile_cost_words_follow_whether_the_cost_excludes_its_source() {
    let holes = Holes {
        most: 3,
        ..Holes::default()
    };
    let plain = Prompt::new(Purpose::ExileCost).most(3);
    let other = Prompt::new(Purpose::ExileOtherCost).most(3);
    let plain_gy = wording(&plain, Some(Zone::Graveyard));
    let other_gy = wording(&other, Some(Zone::Graveyard));
    assert_eq!(holes.title(&plain_gy), "Choose 3");
    assert_eq!(holes.subtitle(&plain_gy), "Exile three cards.");
    assert_eq!(holes.title(&other_gy), "Choose 3");
    assert_eq!(holes.subtitle(&other_gy), "Exile three other cards.");
    let hand_holes = Holes {
        most: 1,
        what: Some("a blue card"),
        ..Holes::default()
    };
    let hand = wording(&Prompt::new(Purpose::ExileCost).most(1), Some(Zone::Hand));
    assert_eq!(hand_holes.title(&hand), "Exile a blue card.");
    assert_eq!(hand_holes.subtitle(&hand), "");
    let gy_one = wording(
        &Prompt::new(Purpose::ExileCost).most(1),
        Some(Zone::Graveyard),
    );
    assert_eq!(hand_holes.title(&gy_one), "Choose One");
    assert_eq!(hand_holes.subtitle(&gy_one), "Exile a blue card.");
    assert_eq!(
        Holes {
            most: 1,
            ..Holes::default()
        }
        .subtitle(&gy_one),
        "Exile a card."
    );
}

const STEPS: [Step; 13] = [
    Step::Untap,
    Step::Upkeep,
    Step::Draw,
    Step::PrecombatMain,
    Step::BeginningOfCombat,
    Step::DeclareAttackers,
    Step::DeclareBlockers,
    Step::FirstStrikeDamage,
    Step::CombatDamage,
    Step::EndOfCombat,
    Step::PostcombatMain,
    Step::End,
    Step::Cleanup,
];

/// Every place a pass leads, on the viewer's turn and on an opponent's.
fn passes() -> impl Iterator<Item = (&'static str, &'static str)> {
    let leads = [
        PassLeads::Halt,
        PassLeads::Resolve,
        PassLeads::CombatDamage,
        PassLeads::NextTurn,
    ]
    .into_iter()
    .chain(STEPS.map(PassLeads::Step));
    leads.flat_map(|leads| {
        [(true, false), (true, true), (false, true), (false, false)]
            .map(|(yours, next_yours)| pass_words(leads, yours, next_yours))
    })
}

/// The pass button always has a label, and a caption wherever passing leads on from the
/// stack.
#[test]
fn the_pass_button_has_words_wherever_it_leads() {
    for (label, caption) in passes() {
        assert!(!label.is_empty());
        assert_eq!(caption.is_empty(), label == "Resolve", "{label}");
    }
}

/// Every template of the table: the piles', the cancel's and the pass button's words, and
/// the target prompt's own, among them.
fn table() -> BTreeSet<&'static str> {
    let mut words = BTreeSet::new();
    words.extend(passes().flat_map(|(label, caption)| [label, caption]));
    words.extend(templates(&OWN_TARGET));
    words.extend(templates(&AIMED));
    words.extend([mode_subtitle(true, false), mode_subtitle(true, true)]);
    words.insert(super::ways::COMPANION_ACTION);
    words.extend([
        super::ways::IMPROVISE_TAP_MANA,
        super::ways::IMPROVISE_SACRIFICE_MANA,
    ]);
    for &purpose in Purpose::ALL {
        words.extend(entries(purpose).flat_map(|entry| templates(&entry)));
        words.extend(PLACES.map(|place| pile_word(purpose, place)));
        for part in PARTS {
            let prompt = Prompt::new(purpose)
                .part(part)
                .places(Place::Top, Place::Top);
            words.extend(end_words(&prompt).into_iter().flatten());
        }
        words.insert(cancel_word(purpose));
    }
    words
}

/// The words in double quotes in `text`.
fn quoted(text: &str) -> Vec<&str> {
    text.split('"').skip(1).step_by(2).collect()
}

/// The entries of `data/ui-conventions.json` that list the words Arena does not show quote
/// the table: a composed entry reworded here is reworded there.
#[test]
fn ui_conventions_quotes_the_tables_composed_words() {
    let data: serde_json::Value = serde_json::from_str(
        &beryl_test_files::read_to_string("data/ui-conventions.json")
            .expect("the conventions' data"),
    )
    .expect("the conventions are JSON");
    let table = table();
    let mut listed = 0;
    for entry in data["entries"].as_array().expect("entries") {
        let name = entry["name"].as_str().expect("a name");
        if entry["kind"] != "not-seen" || !name.starts_with("Words:") {
            continue;
        }
        for words in quoted(entry["rule"].as_str().expect("a rule")) {
            assert!(table.contains(words), "{name}: the table has no {words:?}");
            listed += 1;
        }
    }
    assert!(listed > 0, "no entry lists the composed words");
}

/// Cards put back on top of a library in an order of their own ("Order Cards", as Halimar
/// Depths asks it) lie between "Bottom" at the row's left and "Top" at its right; a scry's
/// piles keep their names, and the cards a look takes are no order.
#[test]
fn cards_ordered_on_the_library_lie_between_bottom_and_top() {
    let order = |first, second| {
        Prompt::new(Purpose::Arrange)
            .part(Part::Second)
            .places(first, second)
    };
    assert_eq!(
        end_words(&order(Place::Top, Place::Top)),
        Some(["Bottom", "Top"])
    );
    assert_eq!(
        end_words(&order(Place::Hand, Place::Bottom)),
        Some(["Bottom", "Top"])
    );
    let scry = Prompt::new(Purpose::Scry).places(Place::Bottom, Place::Top);
    assert_eq!(end_words(&scry.part(Part::Second)), None);
    assert_eq!(
        end_words(&order(Place::Hand, Place::Top).part(Part::First)),
        None
    );
    let triggers = Prompt::new(Purpose::TriggerOrder);
    assert_eq!(end_words(&triggers), Some(["Last", "First"]));
}

/// Where the next turn is taken decides the words of the pass that ends this one, not whose
/// turn this is: an opponent's end step before their own extra turn does not say "My Turn".
#[test]
fn the_end_of_a_turn_names_whose_turn_comes_next() {
    let words = |yours, next_yours| pass_words(PassLeads::NextTurn, yours, next_yours);
    assert_eq!(words(true, false), ("End Turn", "To Opponent's Turn"));
    assert_eq!(words(true, true), ("End Turn", "To My Turn"));
    assert_eq!(words(false, true), ("My Turn", "End Turn"));
    assert_eq!(words(false, false), ("Pass", "To Opponent's Turn"));
}
