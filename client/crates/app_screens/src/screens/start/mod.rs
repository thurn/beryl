//! The start screen's new-game controls, the AI's effort and navigation. The opponent is
//! always the agent the host offers first: the ladder's champion.

mod keys;
mod view;

pub use keys::{KeyInputs, SHORTCUTS, press as shortcut_press};

use game_manual::screens::table_entries::{INVITE, NAME, TableEntries};
use game_table::table::Window;
use game_table::words::Words;
use kit_scene::{Context, Feature};
use kit_ui::element::{Action, Element};
use kit_ui::widgets::screen::ScreenColumn;
use kit_ui::widgets::{FieldState, Fields};
use vellum_protocol::protocol::Status;
use vellum_protocol::{AgentView, DECKS, SessionId, StartRequest};

use super::Screen;

pub const SEED: &str = "seed";

/// The engine steps a decision the opponent searches for each level of the effort slider:
/// 400k, so that the slider's 100 is 40M and its default is 30M.
const WORK_PER_LEVEL: u64 = 400_000;

/// The effort slider's level when the screen opens: 75, which is 30M engine steps a decision,
/// the work the champion searched with before the slider existed.
pub const DEFAULT_EFFORT: u8 = 75;

/// The effort slider's lowest level, 5, which is 2M engine steps a decision: no search at all
/// would not be the champion.
const LEAST_EFFORT: u8 = kit_ui::widgets::STEP;

pub struct StartScreen;

#[derive(Debug)]
pub struct State {
    /// The agent the host offers first, which every game the screen starts is played against.
    agent: Option<String>,
    /// The effort level the player chose with the slider, saved in the settings, or `None`
    /// until they move it.
    own_effort: Option<u8>,
    /// The effort level calibration measured for this machine, or `None` before it has run.
    calibrated_effort: Option<u8>,
    /// The index into `DECKS` of the chosen deck.
    deck: usize,
    fair: bool,
    confirming: bool,
    seed: String,
    /// What a view from a new session should do while the start screen is up.
    waiting: Waiting,
    /// The bug reports the Worker has answered finally, oldest first, listed under the export.
    receipts: Vec<ReportReceipt>,
}

/// One bug report the Worker has answered finally, as the report list shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportReceipt {
    /// When the Worker answered, as text in UTC the host has formatted.
    pub when: String,
    /// The id the Worker gave an accepted report; empty for a refused one.
    pub worker_id: String,
    /// Whether the Worker accepted the report rather than refusing it for good.
    pub accepted: bool,
}

/// What the start screen waits for a new session's view to do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Waiting {
    /// Nothing: a view arriving now leaves the screen as it is.
    #[default]
    Nothing,
    /// Take the player from Start to the game the host resumed at launch.
    Resume,
    /// Enter the game of a fair deal, which the session judges for seconds before the game
    /// starts. Meanwhile the start screen stays up with its start button disabled, rather than
    /// the game screen showing the previous game.
    Deal,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Message {
    Agents(Vec<AgentView>, bool),
    /// A view arrived from a session newer than any the client had shown: the first view at
    /// launch, or the first of a game just started.
    NewSession,
    /// The session refused the game the start button asked for: nothing is waited for any
    /// more, and the form stays as it was.
    StartRefused,
    Leave,
    Open(Screen),
    Start(Option<SessionId>),
    /// Set the effort slider to this level. The slider's own press carries its current level.
    /// The level becomes the player's own and is saved (`Request::SaveEffort`).
    Effort(u8),
    /// The saved effort levels: the player's own and calibration's, as the settings hold them.
    /// The slider shows the player's own level if there is one, else calibration's, else
    /// `DEFAULT_EFFORT`.
    SavedEffort {
        own: Option<u8>,
        calibrated: Option<u8>,
    },
    /// Choose the deck at this index of `DECKS`.
    Deck(usize),
    FairDeal,
    Seed(String),
    /// Set every control of the new-game form at once, as when a new version of the library
    /// takes over the form the previous version showed.
    Restore(Form),
    /// The receipts the host has kept for filed bug reports, oldest first.
    Receipts(Vec<ReportReceipt>),
}

/// The new-game form's values: what a player set on the start screen before starting a game.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Form {
    /// The chosen deck's key (`DeckChoice::key`), which stays the same when `DECKS` is
    /// reordered.
    pub deck: String,
    /// The effort slider's level.
    pub effort: u8,
    pub fair: bool,
    /// What the seed field holds.
    pub seed: String,
}

pub enum Command {
    Concede(SessionId),
    Start(StartRequest),
}

pub enum Request {
    Open(Screen),
    /// Show the start screen until a session view arrives.
    AwaitGame,
    /// Enter the new game after sending the session commands.
    EnterGame,
    /// Let the first session view show the resumed game.
    ResumeGame,
    /// Save this level as the player's own effort (`Settings::effort`).
    SaveEffort(u8),
}

#[derive(Clone, Copy)]
pub struct Inputs<'a> {
    pub tooltip: kit_base::data::flat::Tooltip,
    pub window: Window,
    pub column: Option<ScreenColumn>,
    pub in_progress: bool,
    pub session: Option<SessionId>,
    pub has_recordings: bool,
    pub entries: &'a TableEntries,
    pub fields: &'a Fields,
    /// Turns the screen's messages into text.
    pub words: &'a Words,
}

#[derive(PartialEq)]
pub struct ViewKey {
    tooltip: kit_base::data::flat::Tooltip,
    window: Window,
    column: Option<ScreenColumn>,
    in_progress: bool,
    session: Option<SessionId>,
    has_recordings: bool,
    receipts: Vec<ReportReceipt>,
    entries: TableEntries,
    words: Words,
    seed: FieldState,
    name: FieldState,
    invite: FieldState,
}

impl Feature for StartScreen {
    const SOURCE: &'static str = file!();

    type State = State;
    type Message = Message;
    type Inputs<'a> = Inputs<'a>;
    type ViewKey = ViewKey;
    type Command = Command;
    type Request = Request;

    fn update(
        state: &mut State,
        message: &Message,
        context: &mut Context<'_, Command, Request>,
    ) -> bool {
        match message {
            Message::Agents(agents, before_view) => {
                state.agent = agents.first().map(|agent| agent.name.clone());
                if *before_view {
                    state.waiting = Waiting::Resume;
                    context.request(Request::AwaitGame);
                }
            }
            Message::NewSession => {
                match std::mem::take(&mut state.waiting) {
                    Waiting::Deal => {
                        context.request(Request::EnterGame);
                        return true;
                    }
                    Waiting::Resume => context.request(Request::ResumeGame),
                    Waiting::Nothing => {}
                }
                return false;
            }
            Message::Leave => {
                state.waiting = Waiting::Nothing;
                return false;
            }
            Message::StartRefused => {
                state.waiting = Waiting::Nothing;
                state.confirming = false;
                return true;
            }
            Message::Open(screen) => {
                state.waiting = Waiting::Nothing;
                context.request(Request::Open(*screen));
                return false;
            }
            Message::Start(_) if state.dealing() => return false,
            Message::Start(going_on) => {
                let Some(agent) = state.agent.clone() else {
                    return false;
                };
                let Ok(seed) = seed(&state.seed) else {
                    return false;
                };
                if let Some(session) = going_on {
                    if !state.confirming {
                        state.confirming = true;
                        return true;
                    }
                    context.command(Command::Concede(*session));
                }
                let fair = state.fair;
                context.command(Command::Start(StartRequest {
                    agent,
                    seed,
                    fair,
                    deck: state.deck().key.to_owned(),
                    work: Some(work(state.effort())),
                }));
                state.confirming = false;
                if fair {
                    // The game screen would show the previous game until the deal is judged.
                    state.waiting = Waiting::Deal;
                } else {
                    state.waiting = Waiting::Nothing;
                    context.request(Request::EnterGame);
                }
            }
            Message::Effort(level) => {
                let level = (*level).clamp(LEAST_EFFORT, 100);
                state.own_effort = Some(level);
                context.request(Request::SaveEffort(level));
            }
            Message::SavedEffort { own, calibrated } => {
                state.own_effort = own.map(|level| level.clamp(LEAST_EFFORT, 100));
                state.calibrated_effort = calibrated.map(|level| level.clamp(LEAST_EFFORT, 100));
            }
            Message::Deck(at) => {
                if *at < DECKS.len() {
                    state.deck = *at;
                }
            }
            Message::FairDeal => state.fair = !state.fair,
            Message::Seed(text) => state.seed.clone_from(text),
            Message::Receipts(receipts) => {
                if state.receipts == *receipts {
                    return false;
                }
                state.receipts.clone_from(receipts);
            }
            Message::Restore(form) => {
                // A deck this version does not offer keeps the deck chosen now.
                if let Some(at) = DECKS.iter().position(|deck| deck.key == form.deck) {
                    state.deck = at;
                }
                // The form the previous version showed is the level shown now. It is not saved:
                // the previous version saved the player's own level when they set it.
                let effort = form.effort.clamp(LEAST_EFFORT, 100);
                if effort != state.effort() {
                    state.own_effort = Some(effort);
                }
                state.fair = form.fair;
                state.seed.clone_from(&form.seed);
            }
        }
        true
    }

    fn view_key(state: &State, inputs: &Inputs) -> ViewKey {
        ViewKey {
            tooltip: inputs.tooltip,
            window: inputs.window,
            column: inputs.column,
            in_progress: inputs.in_progress,
            session: inputs.session,
            has_recordings: inputs.has_recordings,
            receipts: state.receipts.clone(),
            entries: inputs.entries.clone(),
            words: inputs.words.clone(),
            seed: inputs.fields.get(SEED),
            name: inputs.fields.get(NAME),
            invite: inputs.fields.get(INVITE),
        }
    }

    fn view(state: &State, inputs: Inputs) -> Element {
        view::start(state, &inputs)
    }
}

impl Default for State {
    fn default() -> Self {
        Self {
            agent: None,
            own_effort: None,
            calibrated_effort: None,
            deck: 0,
            fair: true,
            confirming: false,
            seed: String::new(),
            waiting: Waiting::Nothing,
            receipts: Vec::new(),
        }
    }
}

impl State {
    /// The new-game form's values as the player has set them.
    #[must_use]
    pub fn form(&self) -> Form {
        Form {
            deck: self.deck().key.to_owned(),
            effort: self.effort(),
            fair: self.fair,
            seed: self.seed.clone(),
        }
    }

    /// The level the effort slider shows and a game is started at: the player's own level if
    /// they set one, else the level calibration measured for this machine, else
    /// `DEFAULT_EFFORT`.
    #[must_use]
    pub fn effort(&self) -> u8 {
        self.own_effort
            .or(self.calibrated_effort)
            .unwrap_or(DEFAULT_EFFORT)
    }

    /// The chosen deck.
    fn deck(&self) -> vellum_protocol::DeckChoice {
        DECKS[self.deck.min(DECKS.len() - 1)]
    }

    /// Whether a fair deal was asked for and its game has sent no view yet.
    fn dealing(&self) -> bool {
        self.waiting == Waiting::Deal
    }
}

/// The engine steps a decision the opponent searches at effort `level`.
#[must_use]
pub fn work(level: u8) -> u64 {
    u64::from(level.clamp(LEAST_EFFORT, 100)) * WORK_PER_LEVEL
}

/// The effort slider's label for `level`: its work in millions of engine steps, as `30M`.
#[must_use]
pub fn effort_label(level: u8) -> String {
    format!("{}M", work(level) / 1_000_000)
}

/// The level the effort slider shows, if `action` is its press.
#[must_use]
pub fn effort_level(action: &Action) -> Option<u8> {
    match action.downcast_ref::<Message>()? {
        Message::Effort(level) => Some(*level),
        _ => None,
    }
}

/// What the seed field holds when it is neither blank nor a seed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotASeed;

/// The seed a seed field holding `words` asks for: `Ok(None)` while it is blank, which deals
/// from the clock, and an error unless it is a whole number from 0 to 2^32 - 1.
///
/// # Errors
///
/// When `words` is neither blank nor such a number.
pub fn seed(words: &str) -> Result<Option<u32>, NotASeed> {
    let words = words.trim();
    if words.is_empty() {
        return Ok(None);
    }
    words.parse().map(Some).map_err(|_| NotASeed)
}

/// Whether `view` is of an engine game that goes on, which a new game concedes first: one
/// waiting on a player or playing through a step. A game that is over, a session that stopped
/// and the manual table (`Status::Free`) are not.
#[must_use]
pub fn in_progress(view: Option<&vellum_protocol::PlayerView>) -> bool {
    view.is_some_and(|view| {
        matches!(
            view.status,
            Status::Deciding { .. } | Status::Thinking | Status::Playing
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_effort_is_30m_and_the_slider_runs_from_2m_to_40m() {
        assert_eq!(work(DEFAULT_EFFORT), 30_000_000);
        assert_eq!(effort_label(DEFAULT_EFFORT), "30M");
        assert_eq!(effort_label(0), "2M");
        assert_eq!(effort_label(100), "40M");
    }
}
