use std::collections::BTreeSet;

use beryl_engine::Zone;
use beryl_engine::card::{Part, Place, Prompt, Purpose, Shape};

use beryl_messages::Msg;
use beryl_words::Words;

use super::{
    AIMED, GRAVEYARD_AURA_TARGET, GRAVEYARD_TARGET, Holes, OWN_TARGET, PassLeads, RETARGET_PLAYER,
    SUBMIT_NONE, Said, Source, Worded, X_VALUE, ZONES_BROWSER, cancel_word, class_level, counted,
    end_words, modal_target_title, pass_words, pile_word, zone_tabs,
};
use crate::protocol::Step;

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

/// Every way the words of `purpose` are messages, with every hole filled and with none.
fn said_entries(purpose: Purpose) -> impl Iterator<Item = (Said, Said)> {
    let full = Holes {
        count: 2,
        most: 2,
        cost: Some("{2}{U}"),
        source: Some("Subtlety"),
        name: Some("Nadu"),
        what: Some("an artifact card"),
        from: Some(Zone::Graveyard),
    };
    PARTS.into_iter().flat_map(move |part| {
        PLACES.into_iter().flat_map(move |place| {
            ZONES.into_iter().flat_map(move |zone| {
                (0..=3).map(move |most| {
                    let prompt = Prompt::new(purpose)
                        .part(part)
                        .places(place, Place::None)
                        .most(most);
                    (
                        Holes { most, ..full }.said(&prompt, zone),
                        Holes::default().said(&prompt, zone),
                    )
                })
            })
        })
    })
}

/// The table has words for every purpose and for each button its shape shows, in every way
/// it words the purpose.
#[test]
fn every_purpose_and_button_has_words() {
    for &purpose in Purpose::ALL {
        assert!(!cancel_word(purpose).is_empty(), "{purpose:?}");
        for (entry, _) in said_entries(purpose) {
            // The priority uses its turn button. The mana wheel uses symbols alone.
            assert_eq!(
                entry.title.is_empty(),
                matches!(purpose, Purpose::Priority | Purpose::ManaColor),
                "{purpose:?}"
            );
            let shown: &[(&str, &Msg)] = match purpose.shape() {
                _ if purpose == Purpose::Priority => &[("decline", &entry.decline)],
                _ if purpose == Purpose::ManaColor => &[],
                Shape::Order | Shape::Split | Shape::Number | Shape::Catalog | Shape::Divide => {
                    &[("confirm", &entry.confirm)]
                }
                Shape::YesNo => &[("yes", &entry.yes), ("no", &entry.no)],
                // A mode's buttons are the decision's candidates, worded with them.
                Shape::Mode => &[],
                Shape::Pay => &[("auto", &entry.auto)],
                // A pick may offer its end, whatever it is for: the button that takes
                // nothing has words too.
                Shape::Pick | Shape::Declare => &[
                    ("confirm", &entry.confirm),
                    ("counted", &entry.counted),
                    ("decline", &entry.decline),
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

/// A title never comes out empty for want of a name: with every hole empty it is the unnamed
/// one, and a yes always comes with a no.
#[test]
fn a_title_never_comes_out_empty_for_want_of_a_name() {
    for &purpose in Purpose::ALL {
        for (named, nameless) in said_entries(purpose) {
            assert_eq!(
                named.title.is_empty(),
                nameless.title.is_empty(),
                "{purpose:?}"
            );
            assert_eq!(
                named.subtitle.is_empty(),
                nameless.subtitle.is_empty(),
                "{purpose:?}"
            );
            assert_eq!(named.yes.is_empty(), named.no.is_empty(), "{purpose:?}");
        }
    }
}

/// The legacy templates' holes are filled from the record and the view, and the state's holes
/// stay for whoever holds the state.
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
        fill("{picked} Attacker{s}").as_deref(),
        Some("{picked} Attacker{s}")
    );
    // A card with no name here leaves its title to the unnamed one, and so does no cost.
    assert_eq!(fill("{source}"), None);
}

/// The English prompt files, `data/words/en-US/prompts*.ftl`.
fn prompt_files() -> Vec<String> {
    [
        "prompts",
        "prompts-picks",
        "prompts-candidates",
        "prompts-purposes",
        "prompts-ways",
    ]
    .map(|name| {
        beryl_test_files::read_to_string(format!("data/words/en-US/{name}.ftl"))
            .expect("the English prompt words")
    })
    .into()
}

/// `message` in English.
fn english(message: &Msg) -> String {
    Words::english().format(message)
}

/// The payment words say the cost, and name no mana as `{0}`; a life payment says its count.
#[test]
fn payment_words_say_the_cost_and_the_life() {
    let holes = Holes {
        count: 3,
        cost: Some("{2}{U}"),
        ..Holes::default()
    };
    let said = |purpose, holes: Holes| holes.said(&Prompt::new(purpose), None);
    let unless = said(Purpose::UnlessPays, holes);
    assert_eq!(english(&unless.title), "Pay {2}{U}.");
    assert_eq!(english(&unless.yes), "Pay {2}{U}");
    assert_eq!(english(&unless.no), "Decline");
    let free = said(Purpose::UnlessPays, Holes::default());
    assert_eq!(english(&free.title), "Pay {0}.");
    assert_eq!(english(&free.yes), "");
    let life = said(Purpose::PayLife, holes);
    assert_eq!(english(&life.title), "Pay 3 life?");
    assert_eq!(english(&life.yes), "Pay 3 Life");
    assert_eq!(english(&life.no), "Enters Tapped");
    // Life paid so that a card is not put on an end of its library names that end on its no.
    let unless_life = |end| {
        holes.said(
            &Prompt::new(Purpose::UnlessPaysLife).places(Place::None, end),
            None,
        )
    };
    assert_eq!(english(&unless_life(Place::None).no), "Decline");
    assert_eq!(english(&unless_life(Place::Top).title), "Pay 3 life?");
    assert_eq!(english(&unless_life(Place::Top).no), "Put on Top");
    assert_eq!(english(&unless_life(Place::Bottom).no), "Put on Bottom");
}

/// The buttons that count creatures say "1 Attacker" and "2 Attackers" from the number the
/// session adds.
#[test]
fn declaring_buttons_count_with_a_plural() {
    let attack = Holes::default().said(&Prompt::new(Purpose::Attack), None);
    let words = |n| english(&counted(&attack.confirm, n, 0));
    assert_eq!(
        (words(0).as_str(), words(1).as_str()),
        ("0 Attackers", "1 Attacker")
    );
    assert_eq!(words(2), "2 Attackers");
    assert_eq!(english(&attack.decline), "No Attacks");
    assert_eq!(english(&attack.auto), "All Attack");
    let block = Holes::default().said(&Prompt::new(Purpose::Block).part(Part::Aim), None);
    assert_eq!(english(&block.title), "Choose what to block");
    assert_eq!(english(&counted(&block.confirm, 3, 0)), "3 Blockers");
    assert_eq!(english(&block.decline), "No Blocks");
    assert_eq!(english(&cancel_word(Purpose::Attack)), "Cancel Attacks");
    assert_eq!(english(&cancel_word(Purpose::Block)), "Cancel Blocks");
    assert_eq!(english(&cancel_word(Purpose::Crew)), "Cancel");
}

/// A mode's target title names what it targets, and which of the targets it is where there is
/// more than one.
#[test]
fn a_modes_target_title_counts_its_targets() {
    let title = |subject, pick, total| english(&modal_target_title(subject, pick, total));
    assert_eq!(title(Some("a creature"), 1, 1), "Target a creature.");
    assert_eq!(
        title(Some("a creature"), 1, 2),
        "Target a creature. (1 of 2)"
    );
    assert_eq!(title(None, 2, 1), "Choose any target.");
    assert_eq!(title(None, 2, 3), "Choose any target. (2 of 3)");
    assert_eq!(english(&class_level(2)), "Level 2");
}

#[test]
fn exile_cost_words_follow_whether_the_cost_excludes_its_source() {
    let said = |prompt: &Prompt, zone, holes: Holes| holes.said(prompt, zone);
    let holes = Holes {
        most: 3,
        ..Holes::default()
    };
    let plain = Prompt::new(Purpose::ExileCost).most(3);
    let other = Prompt::new(Purpose::ExileOtherCost).most(3);
    let plain_gy = said(&plain, Some(Zone::Graveyard), holes);
    let other_gy = said(&other, Some(Zone::Graveyard), holes);
    assert_eq!(english(&plain_gy.title), "Choose 3");
    assert_eq!(english(&plain_gy.subtitle), "Exile three cards.");
    assert_eq!(english(&other_gy.title), "Choose 3");
    assert_eq!(english(&other_gy.subtitle), "Exile three other cards.");
    let hand_holes = Holes {
        most: 1,
        what: Some("a blue card"),
        ..Holes::default()
    };
    let one = Prompt::new(Purpose::ExileCost).most(1);
    let hand = said(&one, Some(Zone::Hand), hand_holes);
    assert_eq!(english(&hand.title), "Exile a blue card.");
    assert_eq!(english(&hand.subtitle), "");
    let gy_one = said(&one, Some(Zone::Graveyard), hand_holes);
    assert_eq!(english(&gy_one.title), "Choose One");
    assert_eq!(english(&gy_one.subtitle), "Exile a blue card.");
    let nameless = Holes {
        most: 1,
        ..Holes::default()
    };
    assert_eq!(
        english(&said(&one, Some(Zone::Graveyard), nameless).subtitle),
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
fn passes() -> impl Iterator<Item = (Msg, Msg)> {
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
        assert_eq!(
            caption.is_empty(),
            label == Msg::prompt_pass_resolve(),
            "{label:?}"
        );
    }
}

/// Every string of a prompt that is not a message yet: each purpose's words in every way the
/// table words it, the cancel's, and the standalone strings. Blank strings are left out.
fn table() -> Vec<Worded> {
    let mut words = Vec::new();
    for wording in [OWN_TARGET, AIMED, GRAVEYARD_TARGET] {
        words.extend(wording.all());
    }
    words.extend([RETARGET_PLAYER, X_VALUE, SUBMIT_NONE, GRAVEYARD_AURA_TARGET]);
    words.extend(zone_tabs());
    words.extend(ZONES_BROWSER.all());
    words.retain(|worded| !worded.text.is_empty());
    words
}

/// The words in double quotes in `text`.
fn quoted(text: &str) -> Vec<&str> {
    text.split('"').skip(1).step_by(2).collect()
}

/// The phrases quoted by the entries of `data/ui-conventions.json` that list the words Arena
/// does not show: those of kind "not-seen" whose name begins "Words:".
fn listed_as_composed() -> BTreeSet<String> {
    let data: serde_json::Value = serde_json::from_str(
        &beryl_test_files::read_to_string("data/ui-conventions.json")
            .expect("the conventions' data"),
    )
    .expect("the conventions are JSON");
    let mut listed = BTreeSet::new();
    for entry in data["entries"].as_array().expect("entries") {
        let name = entry["name"].as_str().expect("a name");
        if entry["kind"] == "not-seen" && name.starts_with("Words:") {
            listed.extend(
                quoted(entry["rule"].as_str().expect("a rule"))
                    .into_iter()
                    .map(str::to_owned),
            );
        }
    }
    listed
}

/// A composed string is quoted by a "Words:" entry of `data/ui-conventions.json`, and a
/// phrase such an entry quotes is a string of the table: a composed string added or reworded
/// here is listed or reworded there. Those entries may also quote Arena's own words beside the
/// composed ones, as "Decline" beside "Pay {cost}".
#[test]
fn ui_conventions_quotes_every_composed_word() {
    let listed = listed_as_composed();
    assert!(!listed.is_empty(), "no entry lists the composed words");
    let table = table();
    let unlisted: BTreeSet<&str> = table
        .iter()
        .filter(|worded| worded.source == Source::Composed && !listed.contains(worded.text))
        .map(|worded| worded.text)
        .collect();
    assert!(
        unlisted.is_empty(),
        "composed words that no \"Words:\" entry of data/ui-conventions.json quotes: {unlisted:?}"
    );
    let texts: BTreeSet<&str> = table.iter().map(|worded| worded.text).collect();
    // The words that have moved to messages are in the English file, where a hole is a
    // variable or the number's words.
    let english = prompt_files().join("\n");
    let in_file = |phrase: &str| {
        let message = [
            ("{most:words}", "{ prompt-number-word }"),
            ("{most}", "{ $most }"),
            ("{what}", "{ $what }"),
            ("{from}", "{ $from }"),
            ("{source}", "{ $source }"),
            ("{count}", "{ $count }"),
            ("{mana}", "{ $mana }"),
            // A candidate's name calls the card it names `$card`.
            ("{name}", "{ $card }"),
            ("{cost}", "{ $cost }"),
            ("{have}", "{ $have }"),
            ("{need}", "{ $need }"),
            ("{0}", "{ \"{0}\" }"),
        ]
        .iter()
        .fold(phrase.to_owned(), |text, (hole, variable)| {
            text.replace(hole, variable)
        });
        english.contains(&message)
    };
    let unknown: Vec<&String> = listed
        .iter()
        .filter(|words| !texts.contains(words.as_str()) && !in_file(words))
        .collect();
    assert!(
        unknown.is_empty(),
        "data/ui-conventions.json quotes words no prompt has: {unknown:?}"
    );
}

/// Whether `moment` is `<recording id> <time>`: an 11-character video id, and a time as
/// `just video film` takes it, minutes and seconds with an optional fraction and hours.
fn is_moment(moment: &str) -> bool {
    let Some((id, time)) = moment.split_once(' ') else {
        return false;
    };
    let id_ok = id.len() == 11
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    let (whole, fraction) = time.split_once('.').unwrap_or((time, "0"));
    let parts: Vec<&str> = whole.split(':').collect();
    let digits = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit());
    id_ok
        && digits(fraction)
        && (2..=3).contains(&parts.len())
        && parts.iter().all(|part| digits(part))
        && parts[1..].iter().all(|part| part.len() == 2)
}

/// Every string that Arena shows names at least one moment of the recordings that shows it.
#[test]
fn every_seen_word_cites_a_recording_and_time() {
    for worded in table() {
        if let Source::Seen(at) = worded.source {
            assert!(!at.is_empty(), "{:?} cites no recording", worded.text);
            for moment in at {
                assert!(is_moment(moment), "{:?} cites {moment:?}", worded.text);
            }
        }
    }
}

/// Cards put back on top of a library in an order of their own ("Order Cards", as Halimar
/// Depths asks it) lie between "Bottom" at the row's left and "Top" at its right; a scry's
/// piles keep their names, and the cards a look takes are no order.
#[test]
fn cards_ordered_on_the_library_lie_between_bottom_and_top() {
    let ends = |prompt: &Prompt| end_words(prompt).map(|ends| ends.map(|end| english(&end)));
    let order = |first, second| {
        Prompt::new(Purpose::Arrange)
            .part(Part::Second)
            .places(first, second)
    };
    assert_eq!(
        ends(&order(Place::Top, Place::Top)),
        Some(["Bottom", "Top"].map(str::to_owned))
    );
    assert_eq!(
        ends(&order(Place::Hand, Place::Bottom)),
        Some(["Bottom", "Top"].map(str::to_owned))
    );
    let scry = Prompt::new(Purpose::Scry).places(Place::Bottom, Place::Top);
    assert_eq!(ends(&scry.part(Part::Second)), None);
    assert_eq!(
        ends(&order(Place::Hand, Place::Top).part(Part::First)),
        None
    );
    let triggers = Prompt::new(Purpose::TriggerOrder);
    assert_eq!(ends(&triggers), Some(["Last", "First"].map(str::to_owned)));
}

/// Where the next turn is taken decides the words of the pass that ends this one, not whose
/// turn this is: an opponent's end step before their own extra turn does not say "My Turn".
#[test]
fn the_end_of_a_turn_names_whose_turn_comes_next() {
    let words = |yours, next_yours| {
        let (label, caption) = pass_words(PassLeads::NextTurn, yours, next_yours);
        (english(&label), english(&caption))
    };
    assert_eq!(
        words(true, false),
        ("End Turn".to_owned(), "To Opponent's Turn".to_owned())
    );
    assert_eq!(
        words(true, true),
        ("End Turn".to_owned(), "To My Turn".to_owned())
    );
    assert_eq!(
        words(false, true),
        ("My Turn".to_owned(), "End Turn".to_owned())
    );
    assert_eq!(
        words(false, false),
        ("Pass".to_owned(), "To Opponent's Turn".to_owned())
    );
}

/// Every message of the English prompt file cites the recording and time Arena shows its words
/// at, or says it is composed, in the comment directly above it, and a cited moment is one a
/// recording can show.
#[test]
fn every_message_cites_a_recording_or_says_it_is_composed() {
    let file = prompt_files().join("\n");
    let mut comment: Vec<&str> = Vec::new();
    let mut messages = 0;
    for line in file.lines() {
        if line.starts_with("###") {
            continue;
        }
        if line.starts_with('#') {
            comment.push(line);
        } else if line.starts_with(|c: char| c.is_ascii_alphabetic()) {
            messages += 1;
            let id = line.split('=').next().unwrap_or(line).trim();
            let text = comment.join(" ");
            assert!(
                text.contains("Arena:") || text.contains("Composed:"),
                "{id} has no citation above it"
            );
            // Each moment such a comment names is `<recording id> <time>`.
            for (at, _) in text.match_indices("Arena:") {
                let first = text[at + 6..].trim_start();
                let (id, rest) = first.split_at(11.min(first.len()));
                let time: String = rest
                    .trim_start()
                    .chars()
                    .take_while(|c| c.is_ascii_digit() || matches!(c, ':' | '.'))
                    .collect();
                assert!(
                    is_moment(&format!("{id} {time}")),
                    "{id} {time} is no moment"
                );
            }
        }
        if !line.starts_with('#') {
            comment.clear();
        }
    }
    assert!(messages > 40, "{messages} messages");
}
