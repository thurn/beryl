//! Private looks as shown to each seat and recorded in presentation scripts.

use std::sync::LazyLock;

use vellum_card::effect::build::{draw, look_at, sequence, shuffle, top_of_library, you};
use vellum_card::{Ability, CardDef, Face, Players, Types};
use vellum_cards::CARDS;
use vellum_cards::names::{EXPEDITION_MAP, ISLAND, MISHRAS_BAUBLE, MOUNTAIN, PLAINS, SWAMP};
use vellum_engine::CardTable;
use vellum_scenario::prelude::{ME, P0, P1, Resolve, Scenario, THEM};
use vellum_session::protocol::{Candidate, GameEvent, Side, ZoneName};
use vellum_session::script::{Act, Fact, SeenCards, Table, failure};
use vellum_session::{
    CandidateIndex, Format, Game, PlayerView, ReplayFile, Seat, SessionId, StartGame, Status,
    StopsSetting,
};

pub(super) fn looks(view: &PlayerView) -> impl Iterator<Item = &SeenCards> {
    view.script
        .iter()
        .flat_map(|script| script.beats.iter().flatten())
        .filter_map(|step| match &step.act {
            Act::Set {
                fact: Fact::SeenCards { look },
            } => Some(look),
            _ => None,
        })
}

#[test]
fn expedition_map_shuffles_even_when_its_controller_finds_nothing() {
    const SCENARIO: Scenario = Scenario::new("Expedition Map finds nothing and shuffles")
        .battlefield(P0, &[EXPEDITION_MAP, ISLAND, ISLAND])
        .hand(P0, &[PLAINS])
        .library(P0, &[PLAINS, ISLAND, MOUNTAIN])
        .actions(&[ME.activates(EXPEDITION_MAP, 0), Resolve, ME.done_picking()]);

    let frames = crate::common::views(&SCENARIO, |_, _, _| {});
    for (seat, side) in [(0, Side::YOU), (1, Side::OPPONENT)] {
        let shuffles = frames
            .iter()
            .flat_map(|views| &views[seat].events)
            .filter(
                |event| matches!(event, GameEvent::LibraryShuffled { player } if *player == side),
            )
            .count();
        assert_eq!(shuffles, 1, "seat {seat} should see the library shuffle");
    }
}

#[test]
fn a_bauble_look_shows_only_its_viewer_either_library() {
    const SETUP: Scenario = Scenario::setup()
        .battlefield(P0, &[MISHRAS_BAUBLE])
        .library(P0, &[ISLAND, PLAINS])
        .library(P1, &[SWAMP, MOUNTAIN]);
    const OWN: Scenario = SETUP.titled("look at your library").actions(&[
        ME.activates(MISHRAS_BAUBLE, 0),
        ME.targets_player(ME),
        Resolve,
    ]);
    const OTHER: Scenario = SETUP.titled("look at the opponent's library").actions(&[
        ME.activates(MISHRAS_BAUBLE, 0),
        ME.targets_player(THEM),
        Resolve,
    ]);
    for (scenario, name) in [(OWN, ISLAND), (OTHER, SWAMP)] {
        let frames = crate::common::views(&scenario, |_, _, _| {});
        let shown: Vec<_> = frames.iter().flat_map(|[you, _]| looks(you)).collect();
        assert_eq!(shown.len(), 1, "{}", scenario.name);
        assert_eq!(crate::common::english(&shown[0].title), "Seen Cards");
        assert_eq!(crate::common::english(&shown[0].done), "Done");
        assert_eq!(shown[0].cards.len(), 1);
        assert_eq!(shown[0].cards[0].name, name);
        for [_, them] in &frames {
            assert!(looks(them).next().is_none());
            assert!(
                !them
                    .events
                    .iter()
                    .any(|event| matches!(event, GameEvent::LookedAt { .. }))
            );
        }
    }
}

static LOOK_AND_SHUFFLE: CardDef = vellum_card::definition::card(
    "Test Private Look",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::SORCERY)
        .abilities(&[Ability::spell().effect(&sequence(&[
            look_at(you(), top_of_library(&Players::EachOpponent, 1)),
            draw(Players::EachOpponent, 1),
            shuffle(Players::EachOpponent),
        ]))])],
);

fn play_to_look(game: &mut Game) -> [PlayerView; 2] {
    let mut before = None;
    (0..160)
        .find_map(|_| {
            let view = game.next_view().expect("another view before the look");
            let them = game.opponent_view();
            assert!(looks(&them).next().is_none());
            assert!(
                !them
                    .events
                    .iter()
                    .any(|event| matches!(event, GameEvent::LookedAt { .. }))
            );
            if looks(&view).next().is_some() {
                return Some([before.take().expect("a view preceded the look"), view]);
            }
            if let Status::Deciding { decision } = &view.status {
                let index = decision
                    .candidates
                    .iter()
                    .position(|candidate| {
                        matches!(
                            candidate.option,
                            Candidate::Cast { .. } | Candidate::Keep | Candidate::Play
                        )
                    })
                    .unwrap_or(0);
                let answer = game
                    .answer(decision.id, CandidateIndex(index.try_into().unwrap()))
                    .unwrap();
                game.choose(answer);
            }
            before = Some(view);
            None
        })
        .expect("the seeded game reaches the look")
}

#[test]
fn a_private_look_captures_the_face_before_a_draw_and_shuffle_and_replays_without_done() {
    static DEFINITIONS: &[&CardDef] = &[&LOOK_AND_SHUFFLE];
    static CARDS_WITH_LOOK: LazyLock<CardTable> =
        LazyLock::new(|| CardTable::overriding(&CARDS, DEFINITIONS));
    let start = StartGame {
        format: Format::CONSTRUCTED,
        seed: 9,
        decks: vec![
            vec![(60, LOOK_AND_SHUFFLE.name.to_owned())],
            vec![(60, PLAINS.to_owned())],
        ],
        human: Some(Seat::P0),
        agents: StartGame::others(2, Some(Seat::P0), "random"),
        stops: StopsSetting::EXACT,
        sideboards: Vec::new(),
    };
    let session = SessionId(1);
    let mut game = Game::new(&CARDS_WITH_LOOK, &start, session).unwrap();
    let [before, view] = play_to_look(&mut game);

    let look = looks(&view).next().unwrap();
    assert_eq!(look.cards[0].name, PLAINS);
    let events = &view.events;
    let looked = events
        .iter()
        .position(|event| matches!(event, GameEvent::LookedAt { .. }))
        .unwrap();
    let drew = events
        .iter()
        .position(|event| {
            matches!(
                event,
                GameEvent::Draw {
                    player: Side::OPPONENT,
                    ..
                }
            )
        })
        .unwrap();
    let shuffled = events
        .iter()
        .position(|event| {
            matches!(
                event,
                GameEvent::LibraryShuffled {
                    player: Side::OPPONENT
                }
            )
        })
        .unwrap();
    assert!(looked < drew && drew < shuffled);
    assert!(
        view.objects
            .iter()
            .filter(|object| object.owner == Side::OPPONENT && object.zone == ZoneName::Library)
            .all(|object| object.name.is_none())
    );

    let script = view.script.as_ref().unwrap();
    let steps: Vec<_> = script.beats.iter().flatten().collect();
    let pause = steps
        .iter()
        .position(|s| {
            matches!(
                s.act,
                Act::Set {
                    fact: Fact::SeenCards { .. }
                }
            )
        })
        .unwrap();
    let shuffle = steps
        .iter()
        .position(|s| {
            matches!(
                s.act,
                Act::Set {
                    fact: Fact::Library {
                        player: Side::OPPONENT,
                        ..
                    }
                }
            )
        })
        .unwrap();
    assert!(pause < shuffle);
    assert_eq!(failure(&Table::of(&before), script, &view), None);

    // The session proceeds on rules answers alone. Replaying the saved choices reproduces
    // the game without requiring a browser acknowledgement or presenting old looks again.
    while game.next_view().is_some() {}
    let open = game.open().expect("the game has its next rules decision");
    game.choose(open.answer(open.id(), CandidateIndex(0)).unwrap());
    while game.next_view().is_some() {}
    let save: ReplayFile =
        serde_json::from_slice(&serde_json::to_vec(game.replay()).unwrap()).unwrap();
    let (replayed, resumed) = Game::from_replay(&CARDS_WITH_LOOK, &save, session).unwrap();
    assert_eq!(replayed.replay().log, save.log);
    assert_eq!(replayed.state(), game.state());
    assert!(looks(&resumed).next().is_none());
}
