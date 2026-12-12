//! The start screen's new-game controls (the format and, for Commander, the opponent count; each player's deck, the AI's effort, the seed and the
//! fair deal) and navigation. The opponent is always the agent the host offers first: the
//! ladder's champion.

mod keys;
pub mod menu;
mod view;

pub use keys::{KeyInputs, SHORTCUTS, press as shortcut_press, tool_press};

use game_manual::screens::table_entries::{INVITE, NAME, TableEntries};
use game_table::table::Window;
use game_table::words::Words;
use kit_scene::{Context, Feature};
use kit_ui::element::{Action, Element};
use kit_ui::widgets::screen::ScreenColumn;
use kit_ui::widgets::{FieldState, Fields};
use vellum_protocol::protocol::Status;
use vellum_protocol::{
    AgentView, COMMANDER_FORMAT, DECKS, DeckChoice, RANDOM_DECK, SessionId, StartRequest,
};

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

/// The opponent count the screen opens with in a Commander game: a pod of four.
pub const DEFAULT_OPPONENTS: u8 = 3;

/// The fewest and most AI opponents a Commander game from the screen seats.
pub const OPPONENTS: std::ops::RangeInclusive<u8> = 1..=5;

pub struct StartScreen;

/// The format of the game the screen starts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FormatPick {
    /// A game of fixed decklists between two players, or of the shared deck.
    #[default]
    Constructed,
    /// A game of the human against one to five AI seats, each with a Commander deck.
    Commander,
}

#[derive(Debug)]
pub struct State {
    /// The agent the host offers first, which every game the screen starts is played against.
    agent: Option<String>,
    /// The effort level the player chose with the slider, saved in the settings, or `None`
    /// until they move it.
    own_effort: Option<u8>,
    /// The effort level calibration measured for this machine, or `None` before it has run.
    calibrated_effort: Option<u8>,
    format: FormatPick,
    /// How many AI opponents a Commander game seats.
    opponents: u8,
    /// The player's Commander deck, which the Commander format plays instead of `deck`.
    commander: DeckPick,
    /// The player's deck.
    deck: DeckPick,
    /// The opponent's deck, which a shared deck ignores.
    opponent_deck: DeckPick,
    /// The deck dropdown whose list is open, if any.
    open: Option<Side>,
    fair: bool,
    advanced: bool,
    /// Only another press for this same session can concede it.
    confirming: Option<SessionId>,
    seed: String,
    /// What a view from a new session should do while the start screen is up.
    waiting: Waiting,
}

/// A deck a dropdown of the start screen offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeckPick {
    /// One of the constructed decks of `DECKS`, which the session picks from the game's seed
    /// (`RANDOM_DECK`).
    Random,
    /// The deck at this index of `DECKS`.
    At(usize),
}

impl DeckPick {
    /// The key a start request names this deck by.
    #[must_use]
    pub fn key(self) -> &'static str {
        match self.deck() {
            Some(deck) => deck.key,
            None => RANDOM_DECK,
        }
    }

    /// The pick a start request's `key` names, if this version offers it.
    #[must_use]
    pub fn of_key(key: &str) -> Option<Self> {
        if key == RANDOM_DECK {
            return Some(Self::Random);
        }
        DECKS.iter().position(|deck| deck.key == key).map(Self::At)
    }

    /// The deck of `DECKS` picked, or `None` for a random one.
    #[must_use]
    pub fn deck(self) -> Option<DeckChoice> {
        match self {
            Self::Random => None,
            Self::At(at) => DECKS.get(at).copied(),
        }
    }

    /// Whether this is a deck built for the Commander format.
    #[must_use]
    pub fn is_commander(self) -> bool {
        self.deck()
            .is_some_and(|deck| deck.format == Some(COMMANDER_FORMAT))
    }

    /// The first Commander deck of `DECKS`, which the Commander format opens with.
    fn first_commander() -> Self {
        DECKS
            .iter()
            .position(|deck| deck.format == Some(COMMANDER_FORMAT))
            .map_or(Self::Random, Self::At)
    }

    /// Whether this is the one library both players draw from.
    fn shared(self) -> bool {
        self.deck().is_some_and(|deck| deck.shared)
    }
}

/// Whose deck a dropdown chooses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Own,
    Opponent,
}

/// What the start screen waits for a new session's view to do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Waiting {
    /// Nothing: a view arriving now leaves the screen as it is.
    #[default]
    Nothing,
    /// Take the player from Start to the game the host resumed at launch.
    Resume,
    /// The session confirmed a saved game. Keep Start hidden until the first board.
    Board,
    /// Enter the game of a fair deal, which the session judges for seconds before the game
    /// starts. Meanwhile the start screen stays up with its start button disabled, rather than
    /// the game screen showing the previous game.
    Deal,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Message {
    Menu(menu::MenuAction),
    Agents(Vec<AgentView>, bool),
    Resuming,
    /// A view arrived from a session newer than any the client had shown: the first view at
    /// launch, or the first of a game just started.
    NewSession {
        resuming: bool,
    },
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
    /// Choose the format of the game.
    Format(FormatPick),
    /// Choose how many AI opponents a Commander game seats, from `OPPONENTS`.
    Opponents(u8),
    /// Choose the player's deck, and close its dropdown. A Commander deck sets the deck the
    /// Commander format plays, and any other deck the constructed one.
    Deck(DeckPick),
    /// Choose the opponent's deck, and close its dropdown. A shared deck is not offered.
    OpponentDeck(DeckPick),
    /// Open this side's deck dropdown, or close it if it is open.
    Dropdown(Side),
    /// Close the open deck dropdown, as a press outside its list or Escape does.
    CloseDropdown,
    Advanced,
    FairDeal,
    Seed(String),
    /// Set every control of the new-game form at once, as when a new version of the library
    /// takes over the form the previous version showed.
    Restore(Form),
}

/// The new-game form's values: what a player set on the start screen before starting a game.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Form {
    /// The player's deck's key (`DeckPick::key`), which stays the same when `DECKS` is
    /// reordered.
    pub deck: String,
    /// The opponent's deck's key.
    pub opponent_deck: String,
    /// The format, and the Commander deck's key and opponent count it plays with.
    pub format: FormatPick,
    pub commander: String,
    pub opponents: u8,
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
    ConfirmReplacement,
    Menu(menu::MenuAction),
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
    pub page: Option<menu::Page>,
    pub build: menu::Build,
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
    page: Option<menu::Page>,
    build: menu::Build,
    tooltip: kit_base::data::flat::Tooltip,
    window: Window,
    column: Option<ScreenColumn>,
    in_progress: bool,
    session: Option<SessionId>,
    has_recordings: bool,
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
        // Leaving or changing the setup requires a fresh confirmation.
        let reset = !matches!(message, Message::Start(_)) && state.confirming.take().is_some();
        match message {
            Message::Menu(action) => {
                if state.dealing() {
                    return reset;
                }
                context.request(Request::Menu(*action));
                return reset;
            }
            Message::Agents(agents, before_view) => {
                state.agent = agents.first().map(|agent| agent.name.clone());
                if *before_view && !state.resuming() {
                    state.waiting = Waiting::Resume;
                    context.request(Request::AwaitGame);
                }
            }
            Message::Resuming => {
                state.waiting = Waiting::Board;
                context.request(Request::ResumeGame);
                return reset;
            }
            Message::NewSession { resuming } => {
                match std::mem::take(&mut state.waiting) {
                    Waiting::Deal => {
                        context.request(Request::EnterGame);
                        return true;
                    }
                    Waiting::Resume => context.request(Request::ResumeGame),
                    Waiting::Nothing if *resuming => context.request(Request::ResumeGame),
                    Waiting::Nothing | Waiting::Board => {}
                }
                return reset;
            }
            Message::Leave => {
                state.waiting = Waiting::Nothing;
                return reset;
            }
            Message::StartRefused => {
                state.waiting = Waiting::Nothing;
                return true;
            }
            Message::Open(screen) => {
                state.waiting = Waiting::Nothing;
                context.request(Request::Open(*screen));
                return reset;
            }
            Message::Start(_) if state.dealing() => return false,
            Message::Start(going_on) => return start(state, *going_on, context),
            Message::Effort(level) => {
                let level = (*level).clamp(LEAST_EFFORT, 100);
                state.own_effort = Some(level);
                context.request(Request::SaveEffort(level));
            }
            Message::SavedEffort { own, calibrated } => {
                state.own_effort = own.map(|level| level.clamp(LEAST_EFFORT, 100));
                state.calibrated_effort = calibrated.map(|level| level.clamp(LEAST_EFFORT, 100));
            }
            Message::Format(format) => {
                state.open = None;
                state.format = *format;
            }
            Message::Opponents(count) => {
                if OPPONENTS.contains(count) {
                    state.opponents = *count;
                }
            }
            Message::Deck(pick) => {
                state.open = None;
                if pick.is_commander() {
                    state.commander = *pick;
                } else if pick.deck().is_some() || *pick == DeckPick::Random {
                    state.deck = *pick;
                }
            }
            Message::OpponentDeck(pick) => {
                state.open = None;
                if !pick.shared()
                    && !pick.is_commander()
                    && (pick.deck().is_some() || *pick == DeckPick::Random)
                {
                    state.opponent_deck = *pick;
                }
            }
            Message::Dropdown(side) => {
                state.open = (state.open != Some(*side)).then_some(*side);
            }
            Message::CloseDropdown => {
                if state.open.take().is_none() {
                    return reset;
                }
            }
            Message::Advanced => state.advanced = !state.advanced,
            Message::FairDeal => state.fair = !state.fair,
            Message::Seed(text) => state.seed.clone_from(text),
            Message::Restore(form) => restore(state, form),
        }
        true
    }

    fn view_key(_: &State, inputs: &Inputs) -> ViewKey {
        ViewKey {
            page: inputs.page,
            build: inputs.build,
            tooltip: inputs.tooltip,
            window: inputs.window,
            column: inputs.column,
            in_progress: inputs.in_progress,
            session: inputs.session,
            has_recordings: inputs.has_recordings,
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
            format: FormatPick::Constructed,
            opponents: DEFAULT_OPPONENTS,
            commander: DeckPick::first_commander(),
            deck: DeckPick::Random,
            opponent_deck: DeckPick::Random,
            open: None,
            fair: true,
            advanced: false,
            confirming: None,
            seed: String::new(),
            waiting: Waiting::Nothing,
        }
    }
}

impl State {
    /// The new-game form's values as the player has set them.
    #[must_use]
    pub fn form(&self) -> Form {
        Form {
            deck: self.deck.key().to_owned(),
            opponent_deck: self.opponent_deck.key().to_owned(),
            format: self.format,
            commander: self.commander.key().to_owned(),
            opponents: self.opponents,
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

    /// Whether the extra form controls are visible.
    #[must_use]
    pub fn advanced(&self) -> bool {
        self.advanced
    }

    /// Whether the screen starts a Commander game.
    #[must_use]
    pub fn commander_game(&self) -> bool {
        self.format == FormatPick::Commander
    }

    /// The deck dropdown whose list is open, if any.
    #[must_use]
    pub fn open_dropdown(&self) -> Option<Side> {
        self.open
    }

    /// The host has announced a saved game but has not sent the board yet.
    #[must_use]
    pub fn resuming(&self) -> bool {
        self.waiting == Waiting::Board
    }

    #[must_use]
    /// Whether the screen waits for the session to judge a fair deal and start its game.
    pub fn dealing(&self) -> bool {
        self.waiting == Waiting::Deal
    }
}

/// Sets every control of the form to `form`'s values, as a new version of the library does.
fn restore(state: &mut State, form: &Form) {
    // A deck this version does not offer keeps the deck chosen now.
    if let Some(pick) = DeckPick::of_key(&form.deck).filter(|pick| !pick.is_commander()) {
        state.deck = pick;
    }
    if let Some(pick) = DeckPick::of_key(&form.commander).filter(|p| p.is_commander()) {
        state.commander = pick;
    }
    state.format = form.format;
    if OPPONENTS.contains(&form.opponents) {
        state.opponents = form.opponents;
    }
    if let Some(pick) =
        DeckPick::of_key(&form.opponent_deck).filter(|pick| !pick.shared() && !pick.is_commander())
    {
        state.opponent_deck = pick;
    }
    // The form the previous version showed is the level shown now. It is not saved:
    // the previous version saved the player's own level when they set it.
    let effort = form.effort.clamp(LEAST_EFFORT, 100);
    if effort != state.effort() {
        state.own_effort = Some(effort);
    }
    state.fair = form.fair;
    state.seed.clone_from(&form.seed);
    state.advanced |= seed(&form.seed).is_err();
}

/// Starts the game the form asks for, after asking to confirm when a game `going_on` would be
/// conceded first. Returns whether the screen changed.
fn start(
    state: &mut State,
    going_on: Option<SessionId>,
    context: &mut Context<'_, Command, Request>,
) -> bool {
    let Some(agent) = state.agent.clone() else {
        return false;
    };
    let Ok(seed) = seed(&state.seed) else {
        return false;
    };
    if let Some(session) = going_on {
        if state.confirming != Some(session) {
            state.confirming = Some(session);
            context.request(Request::ConfirmReplacement);
            return true;
        }
        context.command(Command::Concede(session));
    }
    let fair = state.fair;
    let request = if state.commander_game() {
        // The session seats the other Commander decks in the AI seats.
        StartRequest {
            format: Some(COMMANDER_FORMAT.to_owned()),
            opponents: Some(state.opponents),
            agent,
            seed,
            fair,
            deck: state.commander.key().to_owned(),
            opponent_deck: None,
            work: Some(work(state.effort())),
        }
    } else {
        StartRequest {
            format: None,
            opponents: None,
            agent,
            seed,
            fair,
            deck: state.deck.key().to_owned(),
            opponent_deck: (!state.deck.shared()).then(|| state.opponent_deck.key().to_owned()),
            work: Some(work(state.effort())),
        }
    };
    context.command(Command::Start(request));
    state.confirming = None;
    state.open = None;
    if fair {
        // The game screen would show the previous game until the deal is judged.
        state.waiting = Waiting::Deal;
    } else {
        state.waiting = Waiting::Nothing;
        context.request(Request::EnterGame);
    }
    true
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
