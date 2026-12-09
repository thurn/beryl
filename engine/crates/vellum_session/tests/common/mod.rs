//! Card scenarios played for both seats' scripts: small scripted positions
//! played through the engine, each seat's views fed to its screen as the session feeds them.

use std::sync::LazyLock;

use vellum_cards::CARDS;
use vellum_messages::Msg;
use vellum_words::Words;

use vellum_engine::event::Tagged;
use vellum_engine::{Observation, Seat};
use vellum_scenario::Scenario;
use vellum_session::StopsSetting;
use vellum_session::protocol::{Moment, PlayerView, heard, player_view};
use vellum_session::script::{Heard, Names, Screen};

pub mod fixtures;

/// `view` as a game loaded from a file before save format 16 shows it: its stops have the
/// automatic-answer switches the migration gives an old file, paying and ordering triggers
/// automatically outside full control and never choosing a replacement effect.
pub fn before_v16(mut view: PlayerView) -> PlayerView {
    let automatic = !view.stops.full_control;
    view.stops = StopsSetting {
        auto_tap: automatic,
        auto_order: automatic,
        auto_replacement: false,
        ..view.stops
    };
    view
}

static ENGLISH: LazyLock<Words> = LazyLock::new(Words::english);

/// A prompt's state as text with its wording in English, as the client words it: the title,
/// the buttons and the piles' names.
pub fn english_view(view: &vellum_session::prompt::PromptView) -> String {
    use vellum_session::prompt::ShapeBody;
    let mut view = view.clone();
    let literal = |msg: &Msg| Msg::literal(english(msg));
    view.title = literal(&view.title);
    for button in &mut view.buttons {
        button.label = literal(&button.label);
        button.caption = literal(&button.caption);
    }
    if let ShapeBody::Split { piles } = &mut view.body {
        for pile in piles {
            pile.label = literal(&pile.label);
        }
    }
    view.to_string()
}

/// `message` in English, as the client words it.
pub fn english(message: &Msg) -> String {
    ENGLISH.format(message)
}

/// Each seat's views as the scenario plays, the first player's and then the
/// second's, each with its script: the first is the reset its screen starts from, and view
/// `n` comes with what action `n` of the scenario did, with the forced answers after it.
/// Each view is the one a player waiting on the scenario's next answer has: it says which
/// attackers await what they attack and which cards the opponent is handling, and no more of
/// the decision. `tweak` may change view `n` of seat 0 or 1 before its screen sees it.
pub fn views(
    scenario: &Scenario,
    tweak: impl FnMut(usize, u8, &mut PlayerView),
) -> Vec<[PlayerView; 2]> {
    let heard = views_heard(scenario, tweak);
    heard
        .into_iter()
        .map(|seats| seats.map(|(view, _)| view))
        .collect()
}

/// [`views`], each with what the engine said of its events and its stack: what its screen
/// built its script from.
pub fn views_heard(
    scenario: &Scenario,
    tweak: impl FnMut(usize, u8, &mut PlayerView),
) -> Vec<[(PlayerView, Heard); 2]> {
    views_hearing(scenario, tweak, |_, _, _, _| {})
}

/// [`views_heard`], where `hearing` may also change what the engine said of view `n` of a seat
/// (with the view's events) before the seat's screen builds its script from it.
pub fn views_hearing(
    scenario: &Scenario,
    mut tweak: impl FnMut(usize, u8, &mut PlayerView),
    mut hearing: impl FnMut(usize, u8, &PlayerView, &mut Heard),
) -> Vec<[(PlayerView, Heard); 2]> {
    let (table, _) = vellum_scenario::position(&CARDS, scenario).unwrap_or_else(|e| panic!("{e}"));
    // The decision open in each state an action answers.
    let mut open = Vec::new();
    vellum_scenario::visit(&CARDS, scenario, |_, state, decision| {
        open.push((*state, *decision));
    })
    .unwrap_or_else(|e| panic!("{e:?}"));
    let mut screens: [Screen; 2] = Default::default();
    // The stack by the names both seats' scripts call its entries, as a session follows it.
    let mut names = Names::default();
    let mut views = Vec::new();
    vellum_scenario::watch_tagged(&CARDS, scenario, |state, events, tags| {
        let decision = open
            .iter()
            .find(|(asked, _)| asked == state)
            .map(|(_, d)| d);
        let n = views.len();
        let tagged: Vec<Tagged> = (events.iter().zip(tags))
            .map(|(event, &tag)| Tagged { event: *event, tag })
            .collect();
        let said = names.follow(&tagged);
        names.agree(state.stack());
        views.push([0, 1].map(|seat| {
            let obs = Observation::new(state, Seat::new(seat));
            let mut view = player_view(
                &table,
                obs,
                Moment::Thinking {
                    resolving: None,
                    decision,
                },
                StopsSetting::SMART,
                events,
            );
            tweak(n, seat, &mut view);
            let mut heard = heard(&table, obs, events, &said, names.stack().to_vec());
            hearing(n, seat, &view, &mut heard);
            view.script = Some(screens[usize::from(seat)].script(&view, &heard));
            (view, heard)
        }));
    })
    .unwrap_or_else(|e| panic!("{e:?}"));
    views
}

/// Each seat's scripts of a scenario, as text ([`views`]).
pub fn scripts(scenario: &Scenario) -> Vec<[String; 2]> {
    let text = |view: PlayerView| view.script.expect("a view's script").to_string();
    let views = views(scenario, |_, _, _| {});
    views.into_iter().map(|seats| seats.map(text)).collect()
}

/// Script `n` of the scenario, for the player who goes first and for the other.
pub fn script(scenario: &Scenario, n: usize) -> [String; 2] {
    scripts(scenario).swap_remove(n)
}

/// A script's text from its lines.
pub fn text<S: AsRef<str>>(lines: &[S]) -> String {
    let mut text = String::new();
    for line in lines {
        text.push_str(line.as_ref());
        text.push('\n');
    }
    text
}
