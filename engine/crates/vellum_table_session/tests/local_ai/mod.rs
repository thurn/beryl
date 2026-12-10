use std::io::Cursor;
use vellum_messages::Msg;

use vellum_protocol::ipc::{LobbyChange, LobbyUpdate, TableLobbyRequest};
use vellum_protocol::protocol::{Answer, PlayerView, Side, TablePhase, TablePrompt, ZoneName};
use vellum_protocol::script::{Arrow, Subject};
use vellum_protocol::{GameUpdate, SessionIds};
use vellum_table::action::{Adjustment, Destination, Position, Selection, Target};
use vellum_table::deck::{Decks, parse_text};
use vellum_table::state::{Card, Phase, Zone};
use vellum_table::{Action, Log, Refusal, Seat, Table, save};
use vellum_table_session::{TableEvent, TableSessions};

const HUMAN: Seat = Seat(0);
const AI: Seat = Seat(1);

struct Game {
    table: TableSessions,
    lobby: std::sync::mpsc::Receiver<LobbyUpdate>,
    directory: tempfile::TempDir,
}

impl Game {
    fn open(seed: u64, human: &str, ai: &str) -> Self {
        let directory = tempfile::tempdir().unwrap();
        let decks = Decks::new(directory.path().join("decks"));
        for (name, list) in [("Human", human), ("Opponent", ai)] {
            let mut deck = parse_text(list);
            deck.name = name.into();
            decks.save(&deck).unwrap();
        }

        let (updates, lobby) = std::sync::mpsc::channel();
        let table = TableSessions::new(SessionIds::default(), |_| {}).with_events(move |event| {
            if let TableEvent::Lobby(update) = event {
                updates.send(update).unwrap();
            }
        });
        let game = Self {
            table,
            lobby,
            directory,
        };
        game.table.ai_lobby_seeded(seed).unwrap();
        game.table
            .load_ai_deck(decks.load("Opponent").unwrap())
            .unwrap();
        let own = decks.load("Human").unwrap();
        game.change(LobbyChange::LoadDeck {
            main: own.main,
            side: own.side,
        });
        let lobby = game.lobby.try_iter().last().unwrap().view.unwrap();
        assert!(lobby.can_start && lobby.ai);
        assert_eq!(lobby.seats[1].name.as_deref(), Some("AI · Opponent"));
        game
    }

    fn change(&self, change: LobbyChange) {
        self.table
            .change_lobby(TableLobbyRequest { change })
            .unwrap();
    }

    fn start(&self, human_plays: bool) {
        self.change(LobbyChange::Start);
        if matches!(
            self.view().table.unwrap().prompt,
            Some(TablePrompt::Choose { .. })
        ) {
            self.table
                .answer(Answer::Pick {
                    option: usize::from(!human_plays),
                })
                .unwrap();
            self.table.answer(Answer::Done).unwrap();
        }
        assert!(matches!(
            self.view().table.unwrap().prompt,
            Some(TablePrompt::Opening { .. })
        ));
        self.table.answer(Answer::Keep).unwrap();
    }

    fn update(&self) -> GameUpdate {
        self.table.current().unwrap()
    }

    fn view(&self) -> PlayerView {
        self.update().view
    }

    fn replay(&self) -> (Table, Log) {
        save::open(Cursor::new(
            self.table.current_report().unwrap().save.unwrap(),
        ))
        .unwrap()
    }

    fn advance(&self, pass: bool) -> Answer {
        let ai = self.view().table.unwrap().ai.unwrap();
        Answer::AdvanceAi {
            session: ai.session,
            revision: ai.revision,
            pass,
            with_action: false,
        }
    }

    fn next(&self) {
        self.table.answer(self.advance(false)).unwrap();
    }

    fn pass(&self) {
        self.table.answer(self.advance(true)).unwrap();
    }

    fn manual_creature(
        &self,
        name: &str,
        stats: Option<(i32, i32)>,
    ) -> vellum_protocol::protocol::ObjectId {
        self.table
            .act(Action::Token {
                card: Card::Custom {
                    name: name.into(),
                    types: "Creature".into(),
                    stats,
                    colors: vec![],
                },
                count: 1,
                attached_to: None,
                note: None,
                face_down: false,
            })
            .unwrap();
        self.view()
            .objects
            .iter()
            .find(|card| card.name.as_deref() == Some(name))
            .unwrap()
            .slot
    }

    fn phase(&self, phase: Phase) {
        self.table.act(Action::Phase { phase }).unwrap();
    }

    fn arrow(
        &self,
        from: vellum_protocol::protocol::ObjectId,
        to: Target<vellum_protocol::protocol::TableObjectRef>,
    ) {
        let from = lookup(&self.view(), from);
        self.table
            .act(Action::Arrow {
                selection: Selection {
                    objects: vec![from.id],
                    zone: from.zone,
                },
                to,
            })
            .unwrap();
    }
}

fn lookup(
    view: &PlayerView,
    slot: vellum_protocol::protocol::ObjectId,
) -> vellum_table::action::SeenObject<vellum_protocol::protocol::TableObjectRef> {
    let action = view
        .table
        .as_ref()
        .unwrap()
        .object_actions
        .iter()
        .find(|action| action.subject == Subject::Object { slot })
        .unwrap();
    vellum_table::action::SeenObject {
        id: action.reference.clone(),
        zone: action.zone,
    }
}

fn ai_cards(view: &PlayerView, zone: ZoneName, name: &str) -> usize {
    view.objects
        .iter()
        .filter(|card| {
            card.owner == Side::OPPONENT && card.zone == zone && card.name.as_deref() == Some(name)
        })
        .count()
}

#[test]
fn takes_first_turn_without_drawing_and_waits_before_first_attack() {
    let game = Game::open(27, "24 Plains", "12 Forest\n12 Willow Elf");
    game.start(false);
    let view = game.view();
    assert_eq!(view.turn.number, 2);
    assert_eq!(view.turn.active, Side::YOU);
    assert_eq!(view.players.at(Side::OPPONENT).library.len(), 17);
    assert_eq!(ai_cards(&view, ZoneName::Battlefield, "Forest"), 1);
    assert_eq!(ai_cards(&view, ZoneName::Battlefield, "Willow Elf"), 1);
    assert_eq!(view.players.you().life, 20);

    let blocker = game.manual_creature("Blocker", Some((2, 2)));
    game.pass();
    let view = game.view();
    assert_eq!(view.turn.active, Side::OPPONENT);
    assert_eq!(
        view.table.as_ref().unwrap().phase,
        TablePhase::DeclareBlockers
    );
    assert_eq!(view.players.you().life, 20);
    assert_eq!(view.players.at(Side::OPPONENT).library.len(), 16);
    assert_eq!(ai_cards(&view, ZoneName::Battlefield, "Forest"), 2);
    let attacker = view
        .table
        .as_ref()
        .unwrap()
        .arrows
        .iter()
        .find_map(|arrow| match arrow.from {
            Subject::Object { slot } if arrow.arrow == Arrow::Attack => Some(slot),
            _ => None,
        })
        .unwrap();
    game.arrow(blocker, Target::Object(lookup(&view, attacker)));
    let confirm = game.advance(false);
    game.table.answer(confirm.clone()).unwrap();
    assert_eq!(game.table.answer(confirm), Err(Refusal::Stale));
    let view = game.view();
    assert_eq!(view.players.you().life, 20);
    assert_eq!(view.turn.active, Side::YOU);
    assert_eq!(ai_cards(&view, ZoneName::Graveyard, "Willow Elf"), 1);
}

#[test]
fn ai_blocks_human_attack_and_damage_is_applied_once() {
    let game = Game::open(27, "24 Plains", "12 Forest\n12 Willow Elf");
    game.start(false);
    let attacker = game.manual_creature("Attacker", Some((3, 1)));
    game.phase(Phase::DeclareAttackers);
    game.arrow(attacker, Target::Player(AI));
    let confirm = game.advance(false);
    game.table.answer(confirm.clone()).unwrap();
    assert_eq!(game.table.answer(confirm), Err(Refusal::Stale));
    let view = game.view();
    assert_eq!(view.table.as_ref().unwrap().phase, TablePhase::EndOfCombat);
    assert_eq!(view.players.at(Side::OPPONENT).life, 20);
    assert_eq!(ai_cards(&view, ZoneName::Graveyard, "Willow Elf"), 1);
    assert!(
        !view
            .objects
            .iter()
            .any(|card| card.zone == ZoneName::Battlefield
                && card.name.as_deref() == Some("Attacker"))
    );

    let (table, log) = game.replay();
    let batch = log.live_entries().last().unwrap();
    assert!(
        matches!(&batch.action, Action::Batch { actions } if actions.iter().any(|action| matches!(action,
        Action::Phase { phase: vellum_table::state::Phase::CombatDamage })))
    );
    let n = batch.n;
    game.table.act(Action::Undo { entry: Some(n) }).unwrap();
    assert_eq!(
        game.view().table.as_ref().unwrap().phase,
        TablePhase::DeclareBlockers
    );
    assert_eq!(game.view().players.at(Side::OPPONENT).life, 20);
    assert_eq!(
        game.replay().0.battlefield.len(),
        table.battlefield.len() + 2
    );
    game.next();
    assert_eq!(game.replay().0.battlefield.len(), table.battlefield.len());
}

#[test]
fn unknown_combat_stats_keep_all_damage_manual() {
    let game = Game::open(27, "24 Plains", "12 Forest\n12 Willow Elf");
    game.start(false);
    let unknown = game.manual_creature("Unknown", None);
    let known = game.manual_creature("Known", Some((2, 4)));
    game.phase(Phase::DeclareAttackers);
    game.arrow(unknown, Target::Player(AI));
    game.arrow(known, Target::Player(AI));
    game.next();
    let view = game.view();
    assert_eq!(view.table.as_ref().unwrap().phase, TablePhase::CombatDamage);
    assert_eq!(view.players.at(Side::OPPONENT).life, 20);
    game.table
        .act(Action::Life {
            seat: AI,
            adjustment: Adjustment::Add(-3),
        })
        .unwrap();
    game.next();
    let view = game.view();
    assert_eq!(view.table.as_ref().unwrap().phase, TablePhase::EndOfCombat);
    assert_eq!(view.players.at(Side::OPPONENT).life, 17);
}

#[test]
fn stack_blocks_turn_handoff_and_combat_confirmation() {
    let game = Game::open(27, "24 Opt", "24 Forest");
    game.start(false);
    let view = game.view();
    let slot = view.table.as_ref().unwrap().orders.you.hand[0];
    game.table
        .act(Action::Move {
            selection: Selection {
                objects: vec![lookup(&view, slot).id],
                zone: Zone::Hand(HUMAN),
            },
            to: Destination::Zone(Zone::Stack),
            position: Position::Top,
            face: None,
            tapped: None,
        })
        .unwrap();
    let before = game.update();
    assert_eq!(game.table.answer(game.advance(true)), Err(Refusal::INVALID));
    assert_eq!(game.update().view.turn, before.view.turn);
    assert_eq!(
        game.view().table.unwrap().ai.unwrap().error,
        Some(Msg::error_table_clear_stack())
    );
    game.phase(Phase::DeclareAttackers);
    assert_eq!(
        game.table.answer(game.advance(false)),
        Err(Refusal::INVALID)
    );
    assert_eq!(
        game.view().table.unwrap().phase,
        TablePhase::DeclareAttackers
    );
}

#[test]
fn flexible_mana_pays_for_a_multicolor_spell() {
    let game = Game::open(
        27,
        "24 Plains",
        "12 Plateau\n20 Plains\n12 Skyknight Legionnaire",
    );
    game.start(false);
    game.pass();
    game.pass();
    let view = game.view();
    assert_eq!(
        view.table.as_ref().unwrap().phase,
        TablePhase::DeclareBlockers
    );
    assert_eq!(
        ai_cards(&view, ZoneName::Battlefield, "Skyknight Legionnaire"),
        1
    );
    let (table, log) = game.replay();
    let source_count = table
        .battlefield
        .iter()
        .map(|id| &table.objects[id])
        .filter(|card| {
            card.controller == AI
                && card.tapped
                && matches!(card.card.name(), Some("Plains" | "Plateau"))
        })
        .count();
    assert_eq!(source_count, 3);
    assert!(
        log.live_entries()
            .any(|entry| matches!(&entry.action, Action::Batch { actions }
        if matches!(actions.as_slice(),
            [Action::Tap { selection, tapped: true }, Action::Move { .. }, Action::Move { .. }]
            if selection.objects.len() == 3)))
    );
}

#[test]
fn lethal_damage_wins_and_unsupported_compound_text_stays_in_hand() {
    let game = Game::open(
        27,
        "24 Plains",
        "12 Plateau\n8 Lightning Helix\n8 Lightning Bolt",
    );
    game.start(false);
    assert_eq!(
        ai_cards(&game.view(), ZoneName::Graveyard, "Lightning Helix"),
        0
    );
    game.table
        .act(Action::Life {
            seat: HUMAN,
            adjustment: Adjustment::Set(3),
        })
        .unwrap();
    game.pass();
    let (table, log) = game.replay();
    assert!(!table.game_match.in_game);
    assert_eq!(table.game_match.last_winner, Some(AI));
    assert!(log.live_entries().any(|entry| matches!(&entry.action, Action::Batch { actions }
        if actions.iter().any(|action| matches!(action, Action::Life { seat: HUMAN, adjustment: Adjustment::Add(-3) })))));
    assert!(
        !log.live_entries()
            .any(|entry| matches!(&entry.action, Action::Batch { actions }
        if actions.iter().any(|action| matches!(action, Action::Life { seat: AI, .. }))))
    );
}

#[test]
fn unsupported_effects_stay_in_hand_and_empty_library_loses_only_on_a_draw() {
    let game = Game::open(27, "24 Plains", "7 Dark Ritual");
    game.start(false);
    let view = game.view();
    assert_eq!(view.turn.active, Side::YOU);
    assert_eq!(view.table.as_ref().unwrap().orders.opponent.hand.len(), 7);
    assert!(view.players.at(Side::OPPONENT).library.is_empty());
    assert!(view.battlefield.is_empty());
    game.pass();
    let (table, log) = game.replay();
    assert!(
        log.entries()
            .iter()
            .any(|entry| matches!(&entry.action, Action::Batch { actions } if
        actions.iter().any(|action| matches!(action, Action::Draw { seat: AI, count: 1 }))))
    );
    assert!(!table.game_match.in_game);
    assert_eq!(table.game_match.last_winner, Some(HUMAN));
}

#[test]
fn hidden_identity_changes_do_not_change_choices_and_reports_replay_without_new_actions() {
    let play = |human: &str| {
        let game = Game::open(27, human, "12 Forest\n12 Willow Elf");
        game.start(false);
        game.pass();
        let (table, log) = game.replay();
        (game, table, log)
    };
    let (game, before, log) = play("24 Plains");
    let (_, _, other_log) = play("24 Island");
    let decisions = |log: &Log| {
        log.live_entries()
            .filter(|entry| entry.by == AI)
            .map(|entry| entry.action.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(decisions(&log), decisions(&other_log));
    let report = game.table.current_report().unwrap();
    assert_eq!(report.kind, "ai");
    assert_eq!(report.decks[1].name.as_deref(), Some("Opponent"));
    let path = game.directory.path().join("table.jsonl");
    let bytes = report.save.unwrap();
    std::fs::write(&path, &bytes).unwrap();
    game.table.resume_local_file(&path).unwrap();
    assert_eq!(game.replay().0, before);
    assert_eq!(game.table.current_report().unwrap().save.unwrap(), bytes);

    let to = log
        .live_entries()
        .find(|entry| entry.by == HUMAN && matches!(entry.action, Action::NextTurn {}))
        .unwrap()
        .n;
    game.table.act(Action::Rewind { to }).unwrap();
    let (rewound, rewound_log) = game.replay();
    assert_eq!(rewound.revision(), log.entries().last().unwrap().n + 1);
    assert_eq!(rewound.active, AI);
    assert!(matches!(
        rewound_log.entries().last().unwrap().action,
        Action::Rewind { .. }
    ));
    game.next();
    assert_eq!(
        game.view().table.unwrap().phase,
        TablePhase::DeclareBlockers
    );
    assert_eq!(decisions(&game.replay().1), decisions(&log));
}

#[test]
fn draw_trigger_resolves_in_the_cast_and_can_be_rewound() {
    let game = Game::open(27, "24 Plains", "12 Forest\n12 Elvish Visionary");
    game.start(false);
    game.pass();
    let after = game.view();
    assert_eq!(
        ai_cards(&after, ZoneName::Battlefield, "Elvish Visionary"),
        1
    );
    assert_eq!(after.players.at(Side::OPPONENT).library.len(), 15);
    let (_, log) = game.replay();
    let cast = log
        .live_entries()
        .find(|entry| {
            matches!(&entry.action, Action::Batch { actions }
            if matches!(actions.as_slice(), [
                Action::Tap { .. },
                Action::Move { .. },
                Action::Move { .. },
                Action::Draw { seat: AI, count: 1 },
            ]))
        })
        .unwrap();
    game.table.act(Action::Rewind { to: cast.n - 1 }).unwrap();
    let before = game.view();
    assert_eq!(before.players.at(Side::OPPONENT).library.len(), 16);
    assert_eq!(
        ai_cards(&before, ZoneName::Battlefield, "Elvish Visionary"),
        0
    );
    game.next();
    assert_eq!(game.view().players.at(Side::OPPONENT).library.len(), 15);
}

#[test]
fn chump_blocks_only_when_the_attack_would_be_lethal() {
    for life in [4, 5] {
        let game = Game::open(27, "24 Plains", "12 Forest\n12 Willow Elf");
        game.start(false);
        game.table
            .act(Action::Life {
                seat: AI,
                adjustment: Adjustment::Set(life),
            })
            .unwrap();
        let attacker = game.manual_creature("Attacker", Some((4, 4)));
        game.phase(Phase::DeclareAttackers);
        game.arrow(attacker, Target::Player(AI));
        let confirm = game.advance(false);
        game.table.answer(confirm.clone()).unwrap();
        assert_eq!(game.table.answer(confirm), Err(Refusal::Stale));
        let view = game.view();
        if life == 4 {
            assert_eq!(view.players.at(Side::OPPONENT).life, 4);
            assert_eq!(ai_cards(&view, ZoneName::Graveyard, "Willow Elf"), 1);
        } else {
            assert_eq!(view.players.at(Side::OPPONENT).life, 1);
            assert_eq!(ai_cards(&view, ZoneName::Battlefield, "Willow Elf"), 1);
            game.phase(Phase::DeclareBlockers);
            game.next();
            assert_eq!(game.view().players.at(Side::OPPONENT).life, 1);
        }
    }
}

#[test]
fn removal_targets_the_highest_power_creature_and_waits_for_black_mana() {
    let game = Game::open(27, "24 Plains", "14 Swamp\n14 Murder");
    game.start(false);
    let small = game.manual_creature("Smaller", Some((2, 4)));
    let large = game.manual_creature("Larger", Some((5, 4)));
    game.pass();
    assert!(game.view().battlefield.contains(&large));
    game.pass();
    let after = game.view();
    assert!(!after.battlefield.contains(&large));
    assert!(after.battlefield.contains(&small));
    assert_eq!(ai_cards(&after, ZoneName::Graveyard, "Murder"), 1);

    let stuck = Game::open(27, "24 Plains", "14 Forest\n14 Murder");
    stuck.start(false);
    stuck.manual_creature("Target", Some((3, 3)));
    stuck.pass();
    stuck.pass();
    let after = stuck.view();
    assert_eq!(ai_cards(&after, ZoneName::Battlefield, "Forest"), 3);
    assert_eq!(ai_cards(&after, ZoneName::Graveyard, "Murder"), 0);
    assert_eq!(after.turn.active, Side::YOU);
}

#[test]
fn conditional_land_enters_tapped_and_an_unknown_effect_stays_in_hand_with_mana_available() {
    let game = Game::open(27, "24 Plains", "12 Sacred Foundry\n12 Lightning Bolt");
    game.start(false);
    let view = game.view();
    assert!(
        view.objects
            .iter()
            .any(|card| card.zone == ZoneName::Battlefield
                && card.name.as_deref() == Some("Sacred Foundry")
                && card.tapped)
    );
    assert_eq!(view.players.you().life, 20);
    game.pass();
    assert_eq!(game.view().players.you().life, 17);

    let game = Game::open(27, "24 Plains", "12 Swamp\n12 Dark Ritual");
    game.start(false);
    game.pass();
    let view = game.view();
    assert_eq!(ai_cards(&view, ZoneName::Graveyard, "Dark Ritual"), 0);
    assert_eq!(ai_cards(&view, ZoneName::Battlefield, "Swamp"), 2);
    assert!(
        view.objects
            .iter()
            .filter(|card| card.name.as_deref() == Some("Swamp"))
            .all(|land| !land.tapped)
    );
    assert_eq!(view.turn.active, Side::YOU);
}
