//! Replay files (architecture §14): a game's seed, decklists and every choice, which
//! reproduce it. Since version 2, a choice is recorded by what it does ([`crate::save`]), so a
//! later build replays it though its candidates moved. Since version 3, what chance produced
//! is recorded too, each hidden card as a player first learns it and each coin flip
//! ([`vellum_engine::chance`]), so a replay does not depend on the seed. Since version 4, the
//! board as each turn begins is recorded too ([`crate::checkpoint`]), which a replay checks
//! itself against and rebuilds the game from where it can no longer go on. Loading a file
//! upgrades it to the format this build writes first ([`crate::migrate`]).

use std::io::Write;
use std::path::Path;
use vellum_messages::Msg;

use serde::{Deserialize, Serialize};
use vellum_engine::card::Colors;
use vellum_engine::chance::Random;
use vellum_engine::{CardTable, Format, GameTable, LargeCardIx, Seat, TableError};

use crate::checkpoint::Checkpoint;
use crate::game::with_stops_for;
use crate::perturb::Dealt;
use crate::protocol::StopsSetting;
use crate::save::Chosen;
use crate::{SessionError, StartGame};
use crate::{migrate, perturb};

/// A recorded game: how it was set up, and every entry of its choice log.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplayFile {
    /// The file's format: 1 recorded each choice as its index alone, 2 by what it does, 3
    /// also what chance produced, and 4 also the board as each turn begins. A file without one
    /// is version 1.
    #[serde(default = "version_1")]
    pub format_version: u8,
    /// The older engine silently answered a required waterbend choice with one answer.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub legacy_waterbend: bool,
    /// Older games skipped Waterbend review when only nonland mana activations could help.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub legacy_waterbend_mana: bool,
    pub seed: u64,
    /// The rules the game started with, since version 17: `"constructed"`, `"sharedDeck"`
    /// ([`Format::SHARED_DECK`]) or `"commander"` ([`Format::COMMANDER`]).
    #[serde(with = "format_name")]
    pub format: Format,
    /// Each seat's decklist, seat `i` playing `decks[i]`: (count, card name). The game seats
    /// one player for each.
    pub decks: Vec<Vec<(u8, String)>>,
    /// Each seat's sideboard: (count, card name), a seat past the end having none. A file
    /// without one, as every file before sideboards came to sessions was, had none, so the
    /// field needs no format version.
    #[serde(default, skip_serializing_if = "no_sideboards")]
    pub sideboards: Vec<Vec<(u8, String)>>,
    /// The human's seat, or none in a game every seat of which an agent played.
    pub human: Option<u8>,
    /// The agent that played each seat but the human's, by seat, in seat order, since
    /// version 17.
    pub agents: Vec<(u8, String)>,
    /// The priority stops the game began with.
    pub stops: StopsSetting,
    /// Who won the coin flip and chose to play or draw
    /// ([CR 103.1](https://yawgatog.com/resources/magic-rules/#R1031)), since version 3.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chooser: Option<u8>,
    /// The board the game was rebuilt from, as its turn began, where the record before it
    /// could no longer replay ([`crate::Game::from_replay`]): the log goes on from there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<Box<Checkpoint>>,
    pub log: Vec<Entry>,
    /// The commit of the build that last wrote the file, if it said (older files do not).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    /// Each budget the game passed that would have ended it as a stalled game under the
    /// budgets search plays with ([`crate::Game::stalls`]), in the order the session found
    /// them. A file without the field, as every file before the session reported stalls was,
    /// reported none, so the field needs no format version.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stalls: Vec<StallReport>,
}

/// A budget a player's game passed: one of the budgets of [`vellum_engine::Limits::DEFAULT`]
/// that a player's game lifts, which the game played on past, or the one it keeps, which ended
/// it ([`crate::Game::stalls`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StallReport {
    /// Which budget it passed.
    pub reason: crate::protocol::Stall,
    /// The game's turn number when the session found it.
    pub turn: u16,
}

/// The format this build writes. Raising it adds a migration ([`crate::migrate`]).
pub const FORMAT_VERSION: u8 = 18;

fn version_1() -> u8 {
    1
}

fn no_sideboards(sideboards: &[Vec<(u8, String)>]) -> bool {
    sideboards.iter().all(Vec::is_empty)
}

/// How a replay file names its [`ReplayFile::format`].
mod format_name {
    use serde::{Deserialize, Deserializer, Serializer};
    use vellum_engine::Format;

    /// Each format a session plays, by the name a file gives it.
    const NAMES: [(&str, Format); 3] = [
        ("constructed", Format::CONSTRUCTED),
        ("sharedDeck", Format::SHARED_DECK),
        ("commander", Format::COMMANDER),
    ];

    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "serde's `with` passes the field by reference"
    )]
    pub(super) fn serialize<S: Serializer>(format: &Format, out: S) -> Result<S::Ok, S::Error> {
        let (name, _) = NAMES
            .iter()
            .find(|(_, f)| f == format)
            .expect("every format a session plays is named");
        out.serialize_str(name)
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(input: D) -> Result<Format, D::Error> {
        let name = String::deserialize(input)?;
        NAMES
            .iter()
            .find(|(n, _)| *n == name)
            .map(|&(_, format)| format)
            .ok_or_else(|| serde::de::Error::custom(format!("no format is named {name:?}")))
    }
}

/// One entry of the choice log.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Entry {
    /// The answer to the open decision, whichever seat made it.
    Choice(Chosen),
    /// The human changed their stops while their decision was open.
    Stops(StopsSetting),
    /// The human went on from a halt, which the session, not the engine, asked.
    Halt,
    /// The answer the session gave to the human's decision for them (a priority passed, a
    /// trigger ordered under the smart stops), which it finds again as a replay plays on. A
    /// damage assignment or a target it took is played as recorded.
    Auto(Chosen),
    /// The human conceded, at the open decision, theirs or the agent's.
    Concede,
    /// The human took back their latest answer from their open decision
    /// ([`crate::Game::undo`]), including any grouped follow-ups.
    Undo,
    /// The human passed on to their next stop from their open priority
    /// ([`crate::Game::pass_on`]): the pass follows, and the session passes for them after it.
    PassOn,
    /// The human started a combo shortcut from their open priority, and the session ran its
    /// loop for them ([`crate::Game::combo`]), since version 18: the whole run in one entry.
    Combo(crate::save::ComboEntry),
    /// A card no player knew became known, as the entry before it played out: `card` is the
    /// name of what player `player`'s card was. A replay deals it there ([`Random::Reveal`]).
    Reveal { player: u8, card: String },
    /// Player `player` flipped a coin as the entry before it played out, and won or lost.
    Flip { player: u8, won: bool },
    /// The seat randomly selected to start a subgame.
    SubgameStarter(u8),
    /// A card chosen at random from a set of candidates: `card` is the name of `player`'s
    /// card ([`Random::Pick`]).
    Pick { player: u8, card: String },
    /// The board as a turn began, after the entry before it.
    Checkpoint(Box<Checkpoint>),
    /// Player `player` rolled a die with `sides` faces as the entry before it played out, and
    /// it came up `result` ([`Random::Roll`]).
    Roll { player: u8, sides: u8, result: u8 },
}

impl Entry {
    /// The entry recording `outcome`.
    pub(crate) fn of(t: &GameTable, outcome: Random) -> Entry {
        match outcome {
            Random::Reveal { owner, card } => Entry::Reveal {
                player: owner.get(),
                card: t.def(card).name.to_owned(),
            },
            Random::SubgameStarter(seat) => Entry::SubgameStarter(seat.get()),
            Random::Flip { player, won } => Entry::Flip {
                player: player.get(),
                won,
            },
            Random::Pick { owner, card } => Entry::Pick {
                player: owner.get(),
                card: t.def(card).name.to_owned(),
            },
            Random::Roll {
                player,
                sides,
                result,
            } => Entry::Roll {
                player: player.get(),
                sides,
                result,
            },
        }
    }

    /// The outcome of chance this entry records in the game of `t`, if it records one.
    pub(crate) fn random(&self, t: &GameTable) -> Result<Option<Random>, SessionError> {
        let seat = |player: u8| {
            Seat::try_new(player).ok_or_else(|| SessionError::BadReplay {
                reason: Msg::error_replay_no_seat(i64::from(player)),
            })
        };
        let find_card =
            |owner: Seat, card: &str, verb: &str| -> Result<LargeCardIx, SessionError> {
                // In a shared-deck game, both players draw from the single deck stored at seat 0.
                let deck_owner = if t.format() == Format::SHARED_DECK {
                    Seat::P0
                } else {
                    owner
                };
                t.deck(deck_owner)
                    .chain(t.sideboard(owner))
                    .find(|&c: &LargeCardIx| t.def(c).name == card)
                    .ok_or_else(|| SessionError::BadReplay {
                        reason: Msg::error_replay_no_card(i64::from(owner.get()), card, verb),
                    })
            };
        Ok(Some(match self {
            Entry::Reveal { player, card } => {
                let owner = seat(*player)?;
                // A card brought in from outside the game (a wish's pick, a companion) is
                // revealed from the owner's sideboard.
                let card = find_card(owner, card, "reveal")?;
                Random::Reveal { owner, card }
            }
            &Entry::SubgameStarter(player) => Random::SubgameStarter(seat(player)?),
            &Entry::Flip { player, won } => Random::Flip {
                player: seat(player)?,
                won,
            },
            Entry::Pick { player, card } => {
                let owner = seat(*player)?;
                let card = find_card(owner, card, "pick")?;
                Random::Pick { owner, card }
            }
            &Entry::Roll {
                player,
                sides,
                result,
            } => Random::Roll {
                player: seat(player)?,
                sides,
                result,
            },
            _ => return Ok(None),
        }))
    }
}

impl ReplayFile {
    /// How the recorded game was started.
    pub fn start(&self) -> Result<StartGame, SessionError> {
        let seat = |seat: u8| {
            Seat::try_new(seat).ok_or_else(|| SessionError::BadReplay {
                reason: Msg::error_replay_no_seat(i64::from(seat)),
            })
        };
        Ok(StartGame {
            seed: self.seed,
            format: self.format,
            decks: self.decks.clone(),
            human: self.human.map(seat).transpose()?,
            agents: (self.agents.iter())
                .map(|(s, name)| Ok((seat(*s)?, name.clone())))
                .collect::<Result<_, SessionError>>()?,
            stops: self.stops,
            sideboards: self.sideboards.clone(),
        })
    }

    /// The seat at `side` of the views the game published, which are the human's (or the
    /// first seat's, in a game with no human): the position `side` after that seat in turn
    /// order, which is ascending seat order around the table.
    pub fn seat_of(&self, side: crate::protocol::Side) -> u8 {
        let seats = self.decks.len().max(1);
        let viewer = usize::from(self.human.unwrap_or(0));
        u8::try_from((viewer + side.index()) % seats).expect("a seat fits in u8")
    }

    /// The agent that played the first AI seat: in a game a human played against the AI, the
    /// agent every AI seat played, which a report names. Empty in a file of no agent (a
    /// prepared game's).
    pub fn agent(&self) -> &str {
        self.agents.first().map_or("", |(_, name)| name.as_str())
    }

    /// The replay of a new game dealt from `start`'s seed, before its first decision.
    pub fn dealt(start: &StartGame) -> ReplayFile {
        ReplayFile {
            format_version: FORMAT_VERSION,
            legacy_waterbend: false,
            legacy_waterbend_mana: false,
            seed: start.seed,
            format: start.format,
            decks: start.decks.clone(),
            sideboards: start.sideboards.clone(),
            human: start.human.map(Seat::get),
            agents: (start.agents.iter())
                .map(|(seat, name)| (seat.get(), name.clone()))
                .collect(),
            stops: start.stops,
            chooser: None,
            from: None,
            log: Vec::new(),
            commit: None,
            stalls: Vec::new(),
        }
    }

    /// The game's table and its state before the first decision, as the session deals it: in
    /// [`Small`](vellum_engine::Small) when the decks fit it, else in
    /// [`Large`](vellum_engine::Large) ([`Dealt`]).
    pub fn setup(&self, cards: &'static CardTable) -> Result<(GameTable, Dealt), SessionError> {
        let lists = |lists: &[Vec<(u8, String)>]| {
            lists
                .iter()
                .map(|list| {
                    list.iter()
                        .map(|(count, name)| {
                            cards
                                .get(name)
                                .map(|def| (*count, def.name))
                                .ok_or_else(|| SessionError::UnknownCard { name: name.clone() })
                        })
                        .collect::<Result<Vec<_>, _>>()
                })
                .collect::<Result<Vec<_>, _>>()
        };
        let decks = lists(&self.decks)?;
        let sideboards = lists(&self.sideboards)?;
        let format = self.format;
        let built = if format == Format::COMMANDER {
            // A Commander game's sideboards are its commanders, one card each (CR 903.3).
            let identity = |list: &[(u8, &'static str)]| {
                list.first()
                    .map_or(Colors::NONE, |&(_, name)| color_identity(name))
            };
            let identities: Vec<Colors> = sideboards.iter().map(|list| identity(list)).collect();
            GameTable::with_commanders(
                format,
                cards,
                &decks.iter().map(Vec::as_slice).collect::<Vec<_>>(),
                &sideboards.iter().map(Vec::as_slice).collect::<Vec<_>>(),
                &identities,
            )
        } else {
            GameTable::for_seats(
                format,
                cards,
                &decks.iter().map(Vec::as_slice).collect::<Vec<_>>(),
                &sideboards.iter().map(Vec::as_slice).collect::<Vec<_>>(),
            )
        };
        let table = built.map_err(|error| match error {
            TableError::UnknownCard(name) => SessionError::UnknownCard {
                name: name.to_owned(),
            },
            TableError::SideboardTooLarge { player, count } => SessionError::Deck {
                reason: Msg::error_deck_sideboard_too_large(i64::from(player.get()), count as i64),
            },
            TableError::SecondDeck { count } => SessionError::Deck {
                reason: Msg::error_deck_second_deck(count as i64),
            },
            TableError::Seats { count } => SessionError::Deck {
                reason: Msg::error_cause(format!("{count} seats are too many or too few")),
            },
            // A session gives no commanders, and its formats have none.
            TableError::Commander { player, count } => {
                unreachable!("a session's seat {player} with {count} commander cards")
            }
            TableError::Cost { card, unpayable } => SessionError::Deck {
                reason: Msg::error_deck_cost(card, format!("{unpayable:?}")),
            },
            TableError::Trigger { card, unmatched } => SessionError::Deck {
                reason: Msg::error_deck_trigger(card, format!("{unmatched:?}")),
            },
            TableError::Static { card, unapplied } => SessionError::Deck {
                reason: Msg::error_deck_static(card, format!("{unapplied:?}")),
            },
            TableError::Unlisted { card, creates } => SessionError::Deck {
                reason: Msg::error_deck_unlisted(card, creates.to_string()),
            },
            TableError::Zone { card } => SessionError::Deck {
                reason: Msg::error_deck_zone(card),
            },
            TableError::Granted { card } => SessionError::Deck {
                reason: Msg::error_deck_granted(card),
            },
            TableError::Players { card } => SessionError::Deck {
                reason: Msg::error_deck_players(card),
            },
            TableError::Replacement { card, unreplaced } => SessionError::Deck {
                reason: Msg::error_deck_replacement(card, format!("{unreplaced:?}")),
            },
            TableError::Rule { card, unchecked } => SessionError::Deck {
                reason: Msg::error_deck_rule(card, format!("{unchecked:?}")),
            },
            TableError::Subtypes { count } => SessionError::Deck {
                reason: Msg::error_deck_subtypes(count as i64),
            },
            TableError::ManaChange { card } => SessionError::Deck {
                reason: Msg::error_deck_mana_change(card),
            },
            TableError::ManaValue { card } => SessionError::Deck {
                reason: Msg::error_deck_mana_value(card),
            },
        })?;
        let profile = with_stops_for(
            vellum_engine::Profile::SMART,
            self.stops,
            self.start()?.human,
        );
        let state = perturb::new_game(&table, self.seed, profile)?;
        Ok((table, state))
    }

    /// Reads the file at `path`, upgraded to the format this build writes ([`crate::migrate`]).
    pub fn load(path: &Path, cards: &'static CardTable) -> Result<ReplayFile, SessionError> {
        let text = std::fs::read_to_string(path).map_err(SessionError::io(path))?;
        let file = serde_json::from_str(&text).map_err(|e| SessionError::BadReplay {
            reason: Msg::error_cause(e.to_string()),
        })?;
        crate::fault::before_replay(path);
        migrate::to_current(file, cards)
    }

    /// The file as it is written to disk.
    pub fn to_bytes(&self) -> Result<Vec<u8>, SessionError> {
        serde_json::to_vec(self).map_err(|e| SessionError::BadReplay {
            reason: Msg::error_cause(e.to_string()),
        })
    }

    /// Writes the file whole at `path` ([`write_atomic`]). A game in progress writes its file
    /// on a thread of its own instead (`ReplayWriter`); this is for tools and tests.
    pub fn save(&self, path: &Path) -> Result<(), SessionError> {
        write_atomic(path, &self.to_bytes()?).map_err(SessionError::io(path))
    }
}

/// Writes `bytes` to `path` so that a reader, or the next run after a crash or a power loss,
/// sees either the old file or the new one whole: to `<name>.partial` beside it first, synced to
/// disk, then renamed over `path`, and on Unix the folder synced so that the rename is on disk
/// too. A leftover `.partial` file is never taken for a replay, which ends in `.json`.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let partial = path.with_extension("partial");
    let mut file = std::fs::File::create(&partial)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    std::fs::rename(&partial, path)?;
    #[cfg(unix)]
    if let Some(folder) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::File::open(folder)?.sync_all()?;
    }
    Ok(())
}

/// The color identity the card store gives the card `name` (CR 903.4), or no colors for a card
/// it lacks.
fn color_identity(name: &str) -> Colors {
    let Some(record) = vellum_card_store::STORE.card(name) else {
        return Colors::NONE;
    };
    let identity = record.color_identity();
    vellum_card_store::Color::ALL
        .into_iter()
        .zip(Colors::EACH)
        .filter(|&(color, _)| identity.contains(color))
        .fold(Colors::NONE, |all, (_, colors)| all.union(colors))
}
