//! Requests and reports for tables whose two seats do not use a transport.

use std::io;
use std::path::Path;

use beryl_messages::Msg;
use beryl_protocol::ipc::{LobbyChange, LobbyUpdate, TableRequest};
use beryl_protocol::protocol::{AiTableView, Answer, TableAction, TablePrompt};
use beryl_protocol::{GameUpdate, SessionId};
use beryl_table::{Action, Refusal, Table};
use serde_json::Value;

use super::{Emit, EmitEvent, LOCAL, TableDeckSnapshot, TableEvent, TableReportSnapshot};
use crate::{ai, lobby, publication::PublishedTable};

pub(super) struct Local {
    pub(super) table: PublishedTable,
    pub(super) session: SessionId,
    pub(super) seed: u64,
    pub(super) deck_name: Option<String>,
    pub(super) mode: LocalMode,
    pub(super) ai_error: Option<String>,
}

pub(super) enum LocalMode {
    Solo,
    Ai { deck_name: Option<String> },
}

impl LocalMode {
    pub(super) const fn is_ai(&self) -> bool {
        matches!(self, Self::Ai { .. })
    }

    pub(super) const fn seats(&self) -> u8 {
        if self.is_ai() { 2 } else { 1 }
    }

    const fn kind(&self) -> &'static str {
        if self.is_ai() { "ai" } else { "solo" }
    }

    fn ai_name(&self) -> Option<&str> {
        match self {
            Self::Solo => None,
            Self::Ai { deck_name } => deck_name.as_deref(),
        }
    }
}

impl Local {
    pub(super) fn lobby(&self) -> LobbyUpdate {
        let names = self.mode.is_ai().then(|| {
            self.mode
                .ai_name()
                .map_or_else(|| "AI".into(), |deck| format!("AI · {deck}"))
        });
        let mut update = lobby::project(
            self.table.table(),
            LOCAL,
            &[Some("You".into()), names],
            None,
            self.table.choosing_first(),
        );
        if self.mode.is_ai() {
            if let Some(view) = &mut update.view {
                view.ai = true;
                // NextGame resets Ready for linked tables. The AI is ready
                // whenever it has a deck, including when a new game starts.
                view.can_start = view.seats.iter().all(|seat| seat.loaded);
            }
            if let Some(view) = &mut update.game {
                view.ai = true;
            }
        }
        update
    }

    pub(super) fn update(&self) -> GameUpdate {
        Self::project(
            &self.table,
            self.session,
            self.mode.is_ai(),
            self.ai_error.clone(),
        )
    }

    fn project(
        table: &PublishedTable,
        session: SessionId,
        is_ai: bool,
        error: Option<String>,
    ) -> GameUpdate {
        let mut view = table.publication(LOCAL).expect("local seat").view().clone();
        if is_ai {
            view.table.as_mut().expect("manual view").ai = Some(AiTableView {
                session,
                revision: table.table().revision(),
                error: error.map(Msg::Literal).or_else(|| {
                    (table.table().phase == beryl_table::state::Phase::CombatDamage)
                        .then(|| Msg::literal("Resolve combat damage manually."))
                }),
            });
        }
        GameUpdate { session, view }
    }

    fn automate(&mut self, emit: &Emit, advance: Option<(bool, bool)>) -> Result<(), Refusal> {
        let session = self.session;
        self.ai_error = None;
        let mut play = ai::Play::new(&mut self.table, |table| {
            emit(Self::project(table, session, true, None));
        });
        let result = match advance {
            Some((pass, with_action)) => play.advance(pass, with_action),
            None => play.opening(),
        };
        if let Err(error) = result {
            self.ai_error = Some(error.reason.to_owned());
            // The state is already on the feed. Publish the reason without
            // replaying the last committed action's animation.
            let mut update = self.update();
            update.view.script = Some(beryl_protocol::script::Script::default());
            emit(update);
            return Err(error.refusal);
        }
        Ok(())
    }
}

impl Local {
    pub(super) fn send(
        &mut self,
        request: TableRequest,
        emit: &Emit,
        emit_event: &EmitEvent,
    ) -> Result<(), Refusal> {
        let was_playing = self.table.table().game_match.in_game;
        let ai = self.mode.is_ai();
        let result = match request {
            TableRequest::Answer(request) => {
                if let Answer::AdvanceAi {
                    session,
                    revision,
                    pass,
                    with_action,
                } = request.answer
                {
                    if !ai || session != self.session || revision != self.table.table().revision() {
                        return Err(Refusal::Stale);
                    }
                    self.automate(emit, Some((pass, with_action)))
                } else {
                    let opening = ai && self.human_opening();
                    let committed = self.table.answer(LOCAL, request.answer, |_| Ok(()))?;
                    self.ai_error = None;
                    emit(self.update());
                    if opening && committed {
                        self.automate(emit, None)
                    } else {
                        Ok(())
                    }
                }
            }
            TableRequest::Action(action) => {
                if ai && contains_next_turn(&action) {
                    return Err(Refusal::Permission);
                }
                self.table.dispatch_action(LOCAL, action, |_| Ok(()))?;
                self.ai_error = None;
                emit(self.update());
                Ok(())
            }
            TableRequest::Lobby(request) => {
                if matches!(request.change, LobbyChange::LoadDeck { .. }) {
                    self.deck_name = None;
                }
                let starts_ai = ai && request.change == LobbyChange::Start;
                if starts_ai {
                    self.prepare_start(emit)?;
                }
                self.table
                    .apply_lobby_checked(LOCAL, request.change, |_| Ok(()))?;
                self.ai_error = None;
                emit(self.update());
                if starts_ai {
                    self.automate(emit, None)
                } else {
                    Ok(())
                }
            }
        };
        if !was_playing || !self.table.table().game_match.in_game {
            emit_event(TableEvent::Lobby(self.lobby()));
        }
        result
    }

    fn human_opening(&self) -> bool {
        self.table
            .publication(LOCAL)
            .and_then(|publication| publication.view().table.as_ref()?.prompt.as_ref())
            .is_some_and(|prompt| {
                matches!(
                    prompt,
                    TablePrompt::Choose { .. } | TablePrompt::Opening { .. }
                )
            })
    }

    fn prepare_start(&mut self, emit: &Emit) -> Result<(), Refusal> {
        let table = self.table.table();
        if table.game_match.in_game
            || self.table.choosing_first()
            || table
                .game_match
                .seats
                .iter()
                .any(|seat| seat.deck.is_empty() && seat.sideboard.is_empty())
        {
            return Err(Refusal::INVALID);
        }
        if !table.game_match.seats[1].ready {
            self.table.apply_host(
                ai::AI,
                &Action::Ready {
                    seat: ai::AI,
                    ready: true,
                },
            )?;
            emit(self.update());
        }
        Ok(())
    }

    pub(super) fn report(&self) -> TableReportSnapshot {
        let decks = self
            .table
            .table()
            .game_match
            .seats
            .iter()
            .zip(0_u8..)
            .map(|(deck, seat)| TableDeckSnapshot {
                seat,
                name: if seat == 0 {
                    self.deck_name.clone()
                } else {
                    self.mode.ai_name().map(str::to_owned)
                },
                main: deck.deck.clone(),
                side: deck.sideboard.clone(),
            })
            .collect();
        let save = self.save_bytes();
        let reopenable = save.is_some();
        TableReportSnapshot {
            kind: self.mode.kind(),
            update: Some(self.update()),
            decks,
            save,
            reopenable,
        }
    }

    fn save_bytes(&self) -> Option<Vec<u8>> {
        let mut bytes = Vec::new();
        let initial = Table::new(self.mode.seats());
        let mut metadata = serde_json::json!({ "kind": self.mode.kind() });
        if let Some(name) = &self.deck_name {
            metadata["deck"] = name.as_str().into();
        }
        if let Some(name) = self.mode.ai_name() {
            metadata["aiDeck"] = name.into();
        }
        beryl_table::save::write_header_with_metadata(
            &mut bytes,
            &initial,
            self.seed,
            Some(metadata),
        )
        .ok()?;
        for entry in self.table.log().entries() {
            beryl_table::save::append(&mut bytes, entry).ok()?;
        }
        Some(bytes)
    }
}

fn contains_next_turn(action: &TableAction) -> bool {
    match action {
        Action::NextTurn {} => true,
        Action::Batch { actions } => actions.iter().any(contains_next_turn),
        _ => false,
    }
}

pub(super) fn read_local_header(path: &Path) -> (u64, Option<String>, LocalMode) {
    use std::io::BufRead as _;
    let header = std::fs::File::open(path)
        .ok()
        .and_then(|file| {
            let mut line = String::new();
            io::BufReader::new(file).read_line(&mut line).ok()?;
            serde_json::from_str::<Value>(&line).ok()
        })
        .unwrap_or_default();
    let seed = header.get("seed").and_then(Value::as_u64).unwrap_or(0);
    let metadata = &header["metadata"];
    let name = |key: &str| metadata[key].as_str().map(str::to_owned);
    let mode = if metadata["kind"].as_str() == Some("ai") {
        LocalMode::Ai {
            deck_name: name("aiDeck"),
        }
    } else {
        LocalMode::Solo
    };
    (seed, name("deck"), mode)
}
