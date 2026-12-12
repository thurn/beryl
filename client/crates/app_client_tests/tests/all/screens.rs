//! The start screen, driven through the `Page` test driver: choosing an opponent, starting a
//! game, conceding a game in progress first, and the screen's place at startup.

use std::sync::Arc;
use vellum_messages::Msg;

use app_client::command::{Reply, Request};
use app_client::driver::{Duration, OPEN, Page, Recording};
use app_client::{Client, Config};
use app_client::{Failure, Input};
use app_screens::screens::Screen;
use kit_base::data::Data;
use kit_frame::frame::StateBits;
use kit_probe::agent::{self, Rule, TreeOptions};
use kit_ui::input::Input as DeviceInput;
use kit_ui::input::{Insets, Size, Window};
use vellum_protocol::ipc::{
    CONCEDE, ConcedeRequest, FixtureMessage, LIST_AGENTS, START_GAME, TABLE_HOST,
    TABLE_LOBBY_COMMAND, TableHostReply, TableHostRequest, TableHostSettings, TableLink,
};
use vellum_protocol::protocol::{LossReason, OutcomeView, Side, Status};
use vellum_protocol::testing::{ScriptBuilder, ViewBuilder};
use vellum_protocol::{AgentView, SessionError, SessionId, StartRequest};

const START: &str = "button \"Start\"";

/// Three agents, as a host offers them: the start screen plays against the first.
fn agents() -> Vec<AgentView> {
    ["random", "greedy", "expert"]
        .map(|name| AgentView {
            name: name.to_owned(),
            title: Msg::literal(name.to_uppercase()),
            description: Msg::literal(format!("The {name} agent")),
        })
        .to_vec()
}

/// A start request against `agent` with no seed and no fair deal, at the effort slider's
/// default of 30M engine steps a decision.
fn request(agent: &str) -> StartRequest {
    StartRequest {
        format: None,
        opponents: None,
        agent: agent.to_owned(),
        seed: None,
        fair: false,
        deck: vellum_protocol::RANDOM_DECK.to_owned(),
        opponent_deck: Some(vellum_protocol::RANDOM_DECK.to_owned()),
        work: Some(30_000_000),
    }
}

/// The player's deck dropdown, named by its legend.
const OWN_DECK: &str = "button \"YOUR DECK\"";

/// The opponent's deck dropdown.
const OPPONENT_DECK: &str = "button \"OPPONENT'S DECK\"";

/// Chooses `deck` from the dropdown at `dropdown`.
fn pick(page: &mut Page, dropdown: &str, deck: &str) {
    page.press(dropdown);
    page.still();
    page.press(&format!("menuitem \"{deck}\""));
    page.still();
}

/// `messages` played at 1440 by 900, settled.
fn page(messages: Vec<FixtureMessage>) -> Page {
    let size = Size {
        width: 1440.0,
        height: 900.0,
    };
    page_at(messages, size)
}

fn page_at(messages: Vec<FixtureMessage>, size: Size) -> Page {
    let mut page = Page::new(
        crate::test_data::data(),
        Recording(messages).into(),
        Side::YOU,
        size,
    )
    .unwrap();
    page.still();
    page
}

/// How many answers to commands the client has been given so far.
fn replies(page: &Page) -> usize {
    // The start screen asks for the saved tables itself whenever it opens.
    (page.inputs().iter())
        .filter(
            |input| matches!(input, Input::Reply(reply) if !matches!(reply, Reply::TableSaved(_))),
        )
        .count()
}

/// The start screen with no game: the host's agents and the start answered for `agent` alone.
/// The agents arrive before any view, which puts the client on the start screen.
fn no_game(agent: &str) -> Page {
    page(vec![
        FixtureMessage::response(LIST_AGENTS, &agents()),
        FixtureMessage::asked(START_GAME, &request(agent), &()),
    ])
}

#[test]
fn pressing_start_plays_the_first_agent_at_the_effort_the_slider_sets() {
    let at_20m = StartRequest {
        format: None,
        opponents: None,
        work: Some(20_000_000),
        ..request("random")
    };
    let mut page = page(vec![
        FixtureMessage::response(LIST_AGENTS, &agents()),
        FixtureMessage::asked(START_GAME, &at_20m, &()),
    ]);
    assert!(
        page.find(START).states().has(StateBits::PRIMARY),
        "the tree marks Start as the button the screen expects"
    );
    assert!(
        page.try_find("toggle \"GREEDY\"").is_err(),
        "no opponent is offered to choose"
    );
    page.find("text \"30M\"");
    // A press in the slider's middle sets its level to 50, which is 20M.
    page.press("slider \"AI effort\"");
    page.still();
    page.find("text \"20M\"");
    page.press("toggle \"Fair deal\"");
    page.press(START);
    page.still();
    // A start for any other agent or work would not match the recorded request and fail the
    // page.
    assert_eq!(replies(&page), 1, "the start was sent and answered");
    assert!(
        page.try_find(START).is_err(),
        "the game screen replaced the start screen"
    );
}

#[test]
fn choosing_the_shared_deck_sends_its_key_and_keeps_the_fair_deal() {
    let dandan = StartRequest {
        format: None,
        opponents: None,
        deck: "forgetful-fish".to_owned(),
        opponent_deck: None,
        fair: true,
        ..request("random")
    };
    let mut page = page(vec![
        FixtureMessage::response(LIST_AGENTS, &agents()),
        FixtureMessage::asked(START_GAME, &dandan, &()),
    ]);
    page.find("text \"Random vs. Random\"");
    assert!(
        page.find("toggle \"Fair deal\"")
            .states()
            .has(StateBits::SELECTED)
    );
    pick(&mut page, OWN_DECK, "Dandân");
    page.find("text \"Dandân · shared deck\"");
    assert!(
        page.try_find(OPPONENT_DECK).is_err(),
        "a shared deck has no opponent's deck: {}",
        page.tree()
    );
    assert!(
        page.find("toggle \"Fair deal\"")
            .states()
            .has(StateBits::SELECTED)
    );
    page.press(START);
    page.still();
    // A request without the shared deck key or fair deal would not match the recording.
    assert_eq!(replies(&page), 1, "the start was sent and answered");
}

#[test]
fn a_commander_game_sends_its_format_deck_and_opponent_count() {
    let expected = StartRequest {
        format: Some("commander".to_owned()),
        opponents: Some(3),
        deck: "commander-urza".to_owned(),
        opponent_deck: None,
        fair: true,
        ..request("random")
    };
    let mut page = page(vec![
        FixtureMessage::response(LIST_AGENTS, &agents()),
        FixtureMessage::asked(START_GAME, &expected, &()),
    ]);
    page.press("button \"Commander\"");
    page.still();
    // The opponent count opens at 3, and the deck's own opponents are the session's to pick.
    assert!(
        page.try_find(OPPONENT_DECK).is_err(),
        "a Commander game has no opponent's deck: {}",
        page.tree()
    );
    pick(&mut page, OWN_DECK, "Urza");
    page.find("text \"Urza · Commander\"");
    page.press(START);
    page.still();
    // A request with any other format, deck or count would not match the recording.
    assert_eq!(replies(&page), 1, "the start was sent and answered");
}

#[test]
fn each_player_can_play_a_deck_of_their_own_or_a_random_one() {
    let expected = StartRequest {
        format: None,
        opponents: None,
        deck: vellum_protocol::RANDOM_DECK.to_owned(),
        opponent_deck: Some("dimir-hogaak".to_owned()),
        fair: true,
        ..request("random")
    };
    let mut page = page(vec![
        FixtureMessage::response(LIST_AGENTS, &agents()),
        FixtureMessage::asked(START_GAME, &expected, &()),
    ]);
    page.press(OPPONENT_DECK);
    page.still();
    page.find("menuitem \"Jeskai Control\"");
    let rules = [Rule::OnScreen, Rule::Overlap, Rule::TextFits];
    let faults: Vec<String> = (page.faults().into_iter())
        .filter(|fault| rules.contains(&fault.rule))
        .map(|fault| fault.message)
        .collect();
    assert_eq!(faults, Vec::<String>::new(), "the open list");
    assert!(
        page.try_find("menuitem \"Dandân\"").is_err(),
        "the opponent is not offered the shared deck alone: {}",
        page.tree()
    );
    // A press outside the open list closes it and does nothing else.
    page.press("toggle \"Fair deal\"");
    page.still();
    assert!(page.try_find("menuitem \"Jeskai Control\"").is_err());
    assert!(
        page.find("toggle \"Fair deal\"")
            .states()
            .has(StateBits::SELECTED)
    );
    pick(&mut page, OPPONENT_DECK, "Dimir Hogaak");
    pick(&mut page, OWN_DECK, "Random");
    page.find("text \"Random vs. Dimir Hogaak\"");
    page.press(START);
    page.still();
    // A request with any other decks would not match the recording.
    assert_eq!(replies(&page), 1, "the start was sent and answered");
}

#[test]
fn fresh_games_default_to_fair_and_can_opt_out_for_either_deck() {
    for (deck, key) in [
        ("Random", vellum_protocol::RANDOM_DECK.to_owned()),
        ("Dandân", "forgetful-fish".to_owned()),
    ] {
        for fair in [true, false] {
            let expected = StartRequest {
                format: None,
                opponents: None,
                deck: key.clone(),
                opponent_deck: (deck != "Dandân").then(|| vellum_protocol::RANDOM_DECK.to_owned()),
                fair,
                ..request("random")
            };
            let mut page = page(vec![
                FixtureMessage::response(LIST_AGENTS, &agents()),
                FixtureMessage::asked(START_GAME, &expected, &()),
            ]);
            assert!(
                page.find("toggle \"Fair deal\"")
                    .states()
                    .has(StateBits::SELECTED)
            );
            pick(&mut page, OWN_DECK, deck);
            assert!(
                page.find("toggle \"Fair deal\"")
                    .states()
                    .has(StateBits::SELECTED)
            );
            if !fair {
                page.press("toggle \"Fair deal\"");
                assert!(
                    !page
                        .find("toggle \"Fair deal\"")
                        .states()
                        .has(StateBits::SELECTED)
                );
            }
            page.press(START);
            page.still();
            assert_eq!(replies(&page), 1, "start for {deck}, fair={fair}");
        }
    }
}

#[test]
fn the_host_form_defaults_to_internet_and_can_send_a_local_request() {
    for link in [TableLink::Iroh, TableLink::Local] {
        let mut page = page(vec![
            FixtureMessage::response(LIST_AGENTS, &agents()),
            FixtureMessage::asked(
                TABLE_HOST,
                &TableHostRequest {
                    link,
                    settings: TableHostSettings {
                        name: "Host".into(),
                        starting_life: None,
                        starting_hand_size: None,
                    },
                },
                &TableHostReply {
                    invite: String::new(),
                },
            ),
            FixtureMessage::response(TABLE_LOBBY_COMMAND, &()),
        ]);
        page.press("button \"Host a table\"");
        page.type_text("field \"table name\"", "Host");
        page.check();
        let local = "toggle \"Local only\"";
        assert!(!page.find(local).states().has(StateBits::SELECTED));
        if link == TableLink::Local {
            page.press(local);
            assert!(page.find(local).states().has(StateBits::SELECTED));
        }
        page.press("button \"Host\"");
        page.still();
        assert!(
            page.inputs()
                .iter()
                .any(|input| matches!(input, Input::Reply(Reply::TableOpen(Ok(())))))
        );
    }
}

#[test]
fn with_a_game_in_progress_the_start_button_concedes_it_first() {
    let mut view = ViewBuilder::sample();
    view.script(ScriptBuilder::reset().build());
    // The opponent is deciding: a game goes on.
    let mut update = view.update();
    update.view.status = Status::Thinking;
    let mut page = page(vec![
        FixtureMessage::response(LIST_AGENTS, &agents()),
        FixtureMessage::Event {
            event: OPEN.to_owned(),
            payload: "start".into(),
        },
        FixtureMessage::game_update(&update),
        FixtureMessage::asked(
            CONCEDE,
            &ConcedeRequest {
                session: SessionId(1),
            },
            &(),
        ),
        FixtureMessage::asked(START_GAME, &request("random"), &()),
    ]);
    page.find("button \"Return to Game\"");
    page.press("toggle \"Fair deal\"");
    page.press("button \"New Game\"");
    page.still();
    assert_eq!(replies(&page), 0, "the first press only asks to confirm");
    page.press("button \"Concede & Start\"");
    page.still();
    assert_eq!(
        replies(&page),
        2,
        "the concession and the start were both sent"
    );
}

#[test]
fn a_fair_start_keeps_the_start_screen_until_the_new_game_sends_a_view() {
    // The session judges candidate deals for seconds before a fair game starts. The game screen
    // showed the finished game's result all that time, as if the window had frozen.
    let mut view = ViewBuilder::sample();
    view.script(ScriptBuilder::reset().build());
    let mut over = view.update();
    over.view.status = Status::Over {
        outcome: OutcomeView::Win {
            winner: Side::OPPONENT,
            reason: LossReason::Concede,
            by: None,
        },
    };
    let fair = StartRequest {
        format: None,
        opponents: None,
        fair: true,
        ..request("random")
    };
    let mut page = page(vec![
        FixtureMessage::response(LIST_AGENTS, &agents()),
        FixtureMessage::game_update(&over),
        FixtureMessage::asked(START_GAME, &fair, &()),
    ]);
    page.press("button \"New Game\"");
    page.still();
    page.press(START);
    page.still();
    assert_eq!(replies(&page), 1, "the start was sent and answered");
    let dealing = "button \"Dealing…\"";
    assert!(page.find(dealing).states().has(StateBits::DISABLED));
    assert!(
        page.try_find("region \"game over\"").is_err(),
        "{}",
        page.tree()
    );
    // Enter presses the start button, which sends nothing more while the deal is judged.
    page.key(kit_ui::input::KeyCode::Enter);
    page.still();
    assert_eq!(replies(&page), 1, "a second start was sent");
    let mut next = ViewBuilder::sample();
    next.script(ScriptBuilder::reset().build());
    let mut update = next.update();
    update.session = SessionId(over.session.0 + 1);
    page.give_input(Input::Update(Box::new(update)));
    page.still();
    assert!(
        page.try_find("region \"start\"").is_err(),
        "{}",
        page.tree()
    );
    assert!(page.try_find("region \"game over\"").is_err());
}

#[test]
fn a_refused_start_brings_back_the_start_screen_with_a_notice() {
    // The session refused a deck it could not deal, and the start button said "Dealing…"
    // forever: the refusal was only journaled, and the start screen waited for a view that
    // never came. A start without a fair deal had already moved to the game screen.
    for fair in [true, false] {
        let mut page = page(vec![
            FixtureMessage::response(LIST_AGENTS, &agents()),
            FixtureMessage::asked(
                START_GAME,
                &StartRequest {
                    format: None,
                    opponents: None,
                    fair,
                    ..request("random")
                },
                &(),
            ),
        ]);
        if !fair {
            page.press("toggle \"Fair deal\"");
            page.still();
        }
        page.press(START);
        page.still();
        page.give_input(Input::Reply(Reply::Started(Err(SessionError::Deck {
            reason: Msg::error_cause("a deck does not fit".to_owned()),
        }))));
        page.still();
        assert!(
            page.try_find("region \"start\"").is_ok(),
            "fair {fair}: {}",
            page.tree()
        );
        assert!(page.try_find("button \"Dealing…\"").is_err(), "fair {fair}");
        assert!(
            !page.find(START).states().has(StateBits::DISABLED),
            "fair {fair}"
        );
        let tree = page.tree();
        assert!(
            tree.contains("The game could not start."),
            "fair {fair}: {tree}"
        );
    }
}

#[test]
fn a_start_that_stops_the_session_brings_back_the_start_screen() {
    // The session thread panicked while it judged the fair deal of the Lands deck. It caught the
    // panic and said the game stopped, but the start button still said "Dealing…" for good.
    let mut page = page(vec![
        FixtureMessage::response(LIST_AGENTS, &agents()),
        FixtureMessage::asked(
            START_GAME,
            &StartRequest {
                fair: true,
                ..request("random")
            },
            &(),
        ),
    ]);
    page.press(START);
    page.still();
    page.give_input(Input::Failure(Failure::GameStopped));
    page.still();
    assert!(page.try_find("region \"start\"").is_ok(), "{}", page.tree());
    assert!(page.try_find("button \"Dealing…\"").is_err());
    assert!(!page.find(START).states().has(StateBits::DISABLED));
    assert!(page.tree().contains("The game could not start."));
}

#[test]
fn a_seed_that_is_not_a_number_disables_start() {
    let mut page = no_game("random");
    page.type_text("field \"seed\"", "abc");
    page.still();
    assert!(page.find(START).states().has(StateBits::DISABLED));
}

#[test]
fn the_export_button_asks_the_host_to_export_bug_reports() {
    let mut page = no_game("random");
    while page.next_request().is_some() {}
    page.press("button \"Export Bug Reports\"");
    let requests: Vec<Request> = std::iter::from_fn(|| page.next_request()).collect();
    assert_eq!(requests, vec![Request::ExportBugs]);
}

#[test]
fn the_new_game_screen_lists_no_sent_bug_reports() {
    // Players asked for the "Sent <time> · ID <id>" receipt lines under Export Bug Reports to go.
    // The report's capture holds no replayable moment, so this builds the same screen.
    let mut page = no_game("random");
    page.still();
    page.find("button \"Export Bug Reports\"");
    assert!(!page.tree().contains("Sent 20"), "{}", page.tree());
}

#[test]
fn the_first_view_after_the_agents_shows_the_game() {
    // The live app's session thread sends the agents as soon as it has looked for a game to
    // resume, and a resumed game's first view may reach the client after them.
    let mut client = Client::new(crate::test_data::data(), Config::LARGEST);
    let screen = |client: &mut Client| {
        let frame = client.frame(0);
        agent::tree(frame, &TreeOptions::default()).expect("the whole tree needs no locator")
    };
    client.handle(Input::Device(DeviceInput::Surface {
        size: Size {
            width: 1440.0,
            height: 900.0,
        },
        scale: 1.0,
        safe_area: Insets::default(),
    }));
    client.handle(Input::Agents(agents()));
    assert!(screen(&mut client).contains("region \"start\""));
    let mut view = ViewBuilder::sample();
    view.script(ScriptBuilder::reset().build());
    client.handle(Input::Update(Box::new(view.update())));
    assert!(!screen(&mut client).contains("region \"start\""));
}

#[test]
fn the_start_screen_passes_the_checks_at_1440_by_900() {
    let mut page = no_game("random");
    page.check();
}

fn gallery(data: Arc<Data>, size: Size) -> Page {
    Page::in_window(
        data,
        Recording(vec![FixtureMessage::Event {
            event: OPEN.to_owned(),
            payload: "gallery".into(),
        }])
        .into(),
        Side::YOU,
        Window {
            size,
            ..Window::default()
        },
    )
    .unwrap()
}

// The generic checks cannot assert the empty-state text or that Back actually works.
#[test]
fn empty_gallery_shows_the_message_and_back_works() {
    for size in [
        Size {
            width: 1440.0,
            height: 900.0,
        },
        Size {
            width: 393.0,
            height: 759.0,
        },
    ] {
        let mut page = gallery(crate::test_data::data(), size).with_stories(Arc::from([]));
        if size.width < 500.0 {
            page = page.with_safe_area(Insets {
                top: 44.0,
                bottom: 34.0,
                ..Insets::default()
            });
        }
        page.still();
        page.find("text \"No stories available\"");
        page.check();
        page.press("button \"Back\"");
        page.still();
        page.find("region \"start\"");
    }
}

#[test]
fn compact_profiles_can_arrange_the_gallery_differently_in_the_same_window() {
    let data = crate::test_data::data();
    let size = Size {
        width: 759.0,
        height: 393.0,
    };
    let mut stacked = (*data).clone();
    stacked.profiles = data.profiles.selecting("phone").unwrap();
    let mut page = gallery(Arc::new(stacked), size);
    page.still();
    let catalog = page.find("list \"Stories\"").rect();
    let preview = page.find("region \"Story preview\"").rect();
    assert!(catalog.y + catalog.height <= preview.y);

    let mut wide = (*data).clone();
    let (name, _) = game_table::profiles::landscape::SOURCE;
    wide.profiles = wide.profiles.selecting(name).unwrap();
    page.give_input(Input::Data(Arc::new(wide)));
    page.still();
    let catalog = page.find("list \"Stories\"").rect();
    let preview = page.find("region \"Story preview\"").rect();
    assert!(catalog.x + catalog.width <= preview.x);
}

#[test]
fn the_gallery_plays_stories_in_their_authored_window() {
    use app_client::stories::Source;

    let size = Size {
        width: 1440.0,
        height: 900.0,
    };
    let mut page = gallery(crate::test_data::data(), size).with_stories(
        [
            Source::new("story/kit_ui/example", "story element 200x200 desktop\nbutton \"Sample\" #1 25,25 120x50 | widget=button\n"),
            Source::new("story/kit_fx/sample", "story effect 393x759 phone\neffect glow 48,90 110x140\n"),
        ]
        .into(),
    );
    page.still();
    page.find("list \"Stories\"");
    page.find("region \"Story preview\"");
    page.press("button \"story/kit_ui/example\"");
    let inset = page.frame().inset.as_ref().expect("the selected story");
    assert_eq!(
        inset.size,
        Size {
            width: 200.0,
            height: 200.0
        }
    );
    assert!(
        agent::tree(&inset.frame, &TreeOptions::default())
            .unwrap()
            .contains("button \"Sample\"")
    );
    page.find("text \"desktop · 200 × 200\"");

    page.press("button \"story/kit_fx/sample\"");
    let start = page.frame().inset.as_ref().unwrap().frame.draws.clone();
    page.step(Duration(180_000_000));
    let later = &page.frame().inset.as_ref().unwrap().frame.draws;
    assert_ne!(&start, later);
    page.find("text \"phone · 393 × 759\"");
    page.find("button \"Replay\"");

    page.press("button \"Back\"");
    page.still();
    assert!(page.try_find("region \"Story preview\"").is_err());
    assert!(page.frame().inset.as_ref().unwrap().viewport.width <= 0.0);
}

#[test]
fn opening_the_gallery_from_start_turns_off_music() {
    let mut page = no_game("random");
    assert!(
        std::iter::from_fn(|| page.next_request())
            .any(|r| r == Request::Music(Some(app_screens::screens::Music::Menu)))
    );

    page.chord("G");
    page.still();

    page.find("region \"gallery\"");
    assert!(std::iter::from_fn(|| page.next_request()).any(|r| r == Request::Music(None)));
}

/// Runs `body` on a thread with the 1 MB stack an iPhone gives its main thread, where the iOS
/// host builds the client and draws every frame. The desktop's 8 MB main thread and the
/// simulator's hide a client that overflows it.
fn on_one_megabyte_stack(body: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new()
        .stack_size(1 << 20)
        .spawn(body)
        .unwrap()
        .join()
        .expect("the client fits an iPhone main thread's stack");
}

/// On an iPhone the app crashed as it started: listing the stories made the hidden gallery build
/// its first story, and with the client built on the same stack that overflowed it. The story
/// waits until the gallery is shown, and both fit in 1 MB.
#[test]
fn the_gallery_builds_its_story_only_when_shown_within_a_small_stack() {
    on_one_megabyte_stack(|| {
        let size = Size {
            width: 393.0,
            height: 852.0,
        };
        let mut start = Page::in_window(
            crate::test_data::data(),
            Recording(Vec::new()).into(),
            Side::YOU,
            Window {
                size,
                ..Window::default()
            },
        )
        .unwrap()
        .with_stories(app_client::stories::embedded());
        start.still();
        assert!(start.frame().inset.is_none());

        let mut page =
            gallery(crate::test_data::data(), size).with_stories(app_client::stories::embedded());
        page.still();
        page.find("region \"Story preview\"");
        assert!(page.frame().inset.is_some());
    });
}

#[test]
fn the_menu_preview_restores_nested_openers_and_keeps_the_form_draft() {
    use kit_ui::input::Nav;

    let mut page = page(vec![
        FixtureMessage::response(LIST_AGENTS, &agents()),
        FixtureMessage::Event {
            event: OPEN.to_owned(),
            payload: "amethyst".into(),
        },
    ]);
    for name in ["Single Player", "Multiplayer", "Settings", "About"] {
        page.find(&format!("button \"{name}\""));
    }
    page.nav(Nav::Cancel);
    page.still();
    page.press("button \"About\"");
    page.still();
    page.press("button \"Developer Tools\"");
    page.still();
    page.find("button \"Gallery\"");
    page.nav(Nav::Cancel);
    page.still();
    assert_eq!(page.client_mut().handoff()["focus"], "Developer Tools");
    page.press("button \"close\"");
    page.still();
    assert_eq!(page.client_mut().handoff()["focus"], "About");
    page.press("button \"Single Player\"");
    page.still();
    page.press("toggle \"Fair deal\"");
    page.press("button \"close\"");
    page.still();
    page.press("button \"Single Player\"");
    page.still();
    assert_eq!(page.client_mut().handoff()["start"]["fair"], false);
    assert_eq!(replies(&page), 0);
}

#[test]
fn a_saved_game_before_the_agents_replaces_a_preview() {
    let mut view = ViewBuilder::sample();
    view.script(ScriptBuilder::reset().build());
    let mut update = view.update();
    update.view.status = Status::Thinking;
    let mut page = page(vec![
        FixtureMessage::response(LIST_AGENTS, &agents()),
        FixtureMessage::Event {
            event: OPEN.to_owned(),
            payload: "amethyst".into(),
        },
        FixtureMessage::game_update(&update),
    ]);
    assert_eq!(page.client_mut().screen(), Screen::Game);
    assert!(page.frame().menu_faces.is_empty());
    assert!(page.try_find("button \"Single Player\"").is_err());
}
