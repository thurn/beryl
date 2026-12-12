use std::collections::BTreeSet;

use vellum_engine::Zone;
use vellum_engine::card::{Part, Place, Prompt, Purpose, Shape};

use vellum_messages::{Arg, ArgName, MessageId, Msg};
use vellum_words::Words;

use super::{
    Does, Holes, PassLeads, Said, cancel_word, class_level, counted, end_words, modal_target_title,
    pass_words, pile_word,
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
        optional: false,
        cost: Some("{2}{U}"),
        source: Some("Subtlety"),
        foreign: true,
        what: Some("an artifact card"),
        from: Some(Zone::Graveyard),
        does: Does::Nothing,
    };
    // What the asker does words some prompts apart, so each is tried with every one.
    let doing = [Does::Nothing, Does::Connive, Does::Modular, Does::PlayCard];
    PARTS.into_iter().flat_map(move |part| {
        PLACES.into_iter().flat_map(move |place| {
            ZONES.into_iter().flat_map(move |zone| {
                (0..=3)
                    .flat_map(move |most| doing.map(move |does| (most, does)))
                    .map(move |(most, does)| {
                        let prompt = Prompt::new(purpose)
                            .part(part)
                            .places(place, Place::None)
                            .most(most);
                        (
                            Holes { most, does, ..full }.said(&prompt, zone),
                            Holes {
                                does,
                                ..Holes::default()
                            }
                            .said(&prompt, zone),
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
        vellum_test_files::read_to_string(format!("data/words/en-US/{name}.ftl"))
            .expect("the English prompt words")
    })
    .into()
}

/// `message` in English.
fn english(message: &Msg) -> String {
    Words::english().format(message)
}

#[test]
fn optional_number_payments_open_at_zero() {
    let energy = Holes {
        cost: Some("{E}"),
        ..Holes::default()
    }
    .said(&Prompt::new(Purpose::PayAnyCounters), None);
    assert_eq!(english(&energy.title), "Choose amount of {E} to pay.");
    assert_eq!(english(&energy.confirm), "Pay 0");

    let replicate = Holes::default().said(&Prompt::new(Purpose::Replicate), None);
    assert_eq!(english(&replicate.title), "Choose options.");
    assert_eq!(english(&replicate.confirm), "Replicate 0");
}

/// The payment words say the cost, and name no mana as `{0}`; a life payment says its count,
/// with the mana where both are paid together. A spell tax's yes is Auto Pay, since it chooses
/// the mana sources itself and the heading already says the amount.
#[test]
fn payment_words_say_the_cost_and_the_life() {
    let holes = Holes {
        count: 3,
        cost: Some("{2}{U}"),
        ..Holes::default()
    };
    let said = |purpose, holes: Holes| holes.said(&Prompt::new(purpose), None);
    let unless = said(Purpose::UnlessPays, Holes { count: 0, ..holes });
    assert_eq!(english(&unless.title), "Pay {2}{U}.");
    assert_eq!(english(&unless.yes), "Auto Pay");
    assert_eq!(english(&unless.no), "Decline");
    // Mana and life together, as "Ward—{2}, Pay 2 life." asks, name both.
    let both = said(Purpose::UnlessPays, holes);
    assert_eq!(english(&both.title), "Pay {2}{U} and 3 life?");
    assert_eq!(english(&both.yes), "Auto Pay");
    let may = said(
        Purpose::MayPay,
        Holes {
            cost: Some("{1}{C}"),
            ..holes
        },
    );
    assert_eq!(english(&may.title), "Pay {1}{C}?");
    assert_eq!(english(&may.yes), "Pay {1}{C}");
    assert_eq!(english(&may.no), "Decline");
    let free = said(Purpose::UnlessPays, Holes::default());
    assert_eq!(english(&free.title), "Pay {0}.");
    assert_eq!(english(&free.yes), "Auto Pay");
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

/// A pick of one target that may take none says "up to one", as Arena's "Target up to one
/// player." over "Submit 0" (`FGsR_FGChOU` 7:26.5); one that must take a target keeps its article.
#[test]
fn a_target_pick_that_may_take_none_says_up_to_one() {
    let prompt = Prompt::new(Purpose::Target).most(1);
    let title = |optional, what| {
        let holes = Holes {
            most: 1,
            optional,
            what: Some(what),
            ..Holes::default()
        };
        english(&holes.said(&prompt, None).title)
    };
    assert_eq!(title(true, "player"), "Target up to one player.");
    assert_eq!(title(false, "a creature"), "Target a creature.");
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

/// A "may search" names the ability that asks only when it is another player's, as Arena
/// asks the controller of the land Boseiju, Who Endures destroyed.
#[test]
fn another_players_search_question_names_its_source() {
    let holes = Holes {
        source: Some("Boseiju, Who Endures"),
        what: Some("a land card with a basic land type"),
        ..Holes::default()
    };
    let may = Prompt::new(Purpose::MaySearch);
    assert_eq!(
        english(&holes.said(&may, Some(Zone::Library)).title),
        "Search your library for a land card with a basic land type?"
    );
    let foreign = Holes {
        foreign: true,
        ..holes
    };
    assert_eq!(
        english(&foreign.said(&may, Some(Zone::Library)).title),
        "(Boseiju, Who Endures) Search your library for a land card with a basic land type?"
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

/// The words in double quotes in `text`.
fn quoted(text: &str) -> Vec<&str> {
    text.split('"').skip(1).step_by(2).collect()
}

/// The phrases quoted by the entries of `data/ui-conventions.json` that list the words Arena
/// does not show: those of kind "not-seen" whose name begins "Words:".
fn listed_as_composed() -> BTreeSet<String> {
    let data: serde_json::Value = serde_json::from_str(
        &vellum_test_files::read_to_string("data/ui-conventions.json")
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

/// Every id of the English prompt files that has text to format: each message and each of its
/// attributes (`prompt-discard-optional.title`).
fn prompt_message_ids() -> Vec<MessageId> {
    let mut ids = Vec::new();
    for file in prompt_files() {
        let mut message = "";
        for line in file.lines() {
            let column_zero = line.starts_with(|c: char| c.is_ascii_alphabetic());
            if column_zero {
                message = line.split('=').next().unwrap_or(line).trim();
                ids.extend(MessageId::parse(message));
            } else if let Some(attribute) = line.trim_start().strip_prefix('.')
                && !message.is_empty()
                && let Some((name, _)) = attribute.split_once('=')
            {
                ids.extend(MessageId::parse(&format!("{message}.{}", name.trim())));
            }
        }
    }
    ids
}

/// The texts that the English prompt files can say, every message and attribute formatted
/// with sample arguments.
///
/// Every variable is given once as a number (1 and then 2, so a plural selector takes each of
/// its branches) and once as text that names the variable itself, `{count}`, so that the
/// formatted text is how the conventions' entries write a hole. The conventions write the
/// number's words as `{most:words}` where the files nest `prompt-number-word`, and call a
/// candidate's card `{name}` where the files call it `$card`, so each of those is a second
/// way to fill the variable.
fn formatted_prompt_texts() -> BTreeSet<String> {
    let words = Words::english();
    let mut texts = BTreeSet::new();
    let literal = |name: ArgName, most_words: bool, card_is_name: bool| {
        let text = match name.as_str() {
            "most" if most_words => "{most:words}".to_owned(),
            "card" if card_is_name => "{name}".to_owned(),
            other => format!("{{{other}}}"),
        };
        Arg::Text(text)
    };
    for id in prompt_message_ids() {
        let mut texts_of = |args: Vec<(ArgName, Arg)>| {
            texts.insert(words.format(&Msg::Id(id, args)));
        };
        for number in [1, 2] {
            texts_of(
                ArgName::ALL
                    .iter()
                    .map(|&n| (n, Arg::Number(number)))
                    .collect(),
            );
        }
        for (most_words, card_is_name) in
            [(false, false), (true, false), (false, true), (true, true)]
        {
            texts_of(
                ArgName::ALL
                    .iter()
                    .map(|&n| (n, literal(n, most_words, card_is_name)))
                    .collect(),
            );
        }
    }
    texts
}

/// A phrase that an entry of `data/ui-conventions.json` quotes as words Arena does not show is
/// the whole text of a message or attribute in the English prompt files: a composed string added
/// or reworded there is reworded in that entry. Those entries may also quote Arena's own words
/// beside the composed ones, as "Decline" beside "Pay {cost}".
#[test]
fn ui_conventions_quotes_every_composed_word() {
    let listed = listed_as_composed();
    assert!(!listed.is_empty(), "no entry lists the composed words");
    let texts = formatted_prompt_texts();
    let unknown: Vec<&String> = listed
        .iter()
        .filter(|words| !texts.contains(*words))
        .collect();
    assert!(
        unknown.is_empty(),
        "data/ui-conventions.json quotes words that no prompt message says in full: {unknown:?}"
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
        if let Some(words) = line.strip_prefix('#') {
            // Without the `#`, a moment whose time wraps onto the next comment line still
            // reads as `<recording id> <time>` once the lines are joined.
            comment.push(words.trim());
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
