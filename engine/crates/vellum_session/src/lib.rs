//! Game sessions (architecture §19.2, decisions D12 to D14): a human against an agent, one
//! game at a time on its own thread ([`Sessions`]), the [`PlayerView`] protocol the UI draws
//! from, the app's IPC names ([`ipc`]) and the replay files that reproduce a game.
//!
//! The UI never sees a `State`: each view is built from the human's `Observation`, so it
//! holds only what they know.

pub mod ai;
pub mod bugs;
pub mod card_records;
pub mod checkpoint;
pub mod corpus;
pub mod fair;
pub mod fault;
mod game;
pub mod ipc;
pub mod journal;
mod ledger;
pub mod migrate;
pub mod perturb;
pub mod preview;
pub mod printings;
pub mod prompt;
pub mod protocol;
pub mod replay;
pub mod save;
pub mod script;
mod session;
mod sessions;
mod writer;

pub use game::{Answer, Game, OpenDecision, UNDO_POINTS, with_stops, with_stops_for};
pub use prompt::trigger_to_stack;
pub use protocol::{CandidateIndex, DecisionId, PlayerView, SessionId, Status, StopsSetting};
pub use replay::ReplayFile;
pub use session::{Progress, THREAD as SESSION_THREAD};
pub use sessions::{
    Resumed, Sessions, check_resume, newest_save, start_commander, start_game, start_match,
};
pub use vellum_engine::{Format, Seat};
use vellum_engine::{GameTable, Small, State};

pub use perturb::Deal;
use vellum_messages::{MessageId, Msg};
pub use vellum_protocol::{
    AgentView, GameUpdate, SessionError, SessionIds, StartRequest, WIRE_HASH, wire_hash,
};
use vellum_search::GameAgent;

/// How to start a game.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartGame {
    /// The game's seed; each agent's is derived from it.
    pub seed: u64,
    /// The rules the game starts with. In a shared-deck game ([`Format::SHARED_DECK`]) `decks[0]`
    /// is the shared list, and `decks[1]` and both sideboards are empty.
    pub format: Format,
    /// Each seat's decklist, seat `i` playing `decks[i]`: (count, card name). The game seats
    /// one player for each.
    pub decks: Vec<Vec<(u8, String)>>,
    /// The human's seat, or none in a game every seat of which an agent plays (a recording's).
    pub human: Option<Seat>,
    /// The agent that plays each seat but the human's, by its name
    /// ([`vellum_search::AGENTS`]), in seat order.
    pub agents: Vec<(Seat, String)>,
    pub stops: StopsSetting,
    /// Each seat's sideboard, its cards outside the game (in a Commander game, its commander,
    /// one card, which starts in the command zone): (count, card name), seat `i` having
    /// `sideboards[i]`, and a seat past its end none. A wish such as Burning Wish picks from
    /// it, and a companion such as Lurrus of the Dream-Den is revealed from it before the game.
    pub sideboards: Vec<Vec<(u8, String)>>,
}

impl StartGame {
    /// The agent named `agent` in every seat of a game of `seats` but `human`'s, in seat
    /// order: [`StartGame::agents`] for a game of one human against the AI.
    pub fn others(seats: u8, human: Option<Seat>, agent: impl AsRef<str>) -> Vec<(Seat, String)> {
        Seat::ALL[..usize::from(seats)]
            .iter()
            .filter(|&&seat| Some(seat) != human)
            .map(|&seat| (seat, agent.as_ref().to_owned()))
            .collect()
    }

    /// How many seats the game has: one for each deck.
    pub fn seats(&self) -> u8 {
        u8::try_from(self.decks.len()).expect("a seat count fits in u8")
    }
}

/// A game set up by hand rather than dealt from a seed (UI fixtures): its table, the state
/// before its next decision, and the agents that play it.
pub struct Prepared<L: Deal = Small> {
    pub table: GameTable,
    /// The state in the layout the game needs: [`Large`] for a Commander table.
    pub state: State<L>,
    pub human: Seat,
    pub stops: StopsSetting,
    /// The agent that plays each seat but the human's.
    pub agents: Vec<(Seat, Box<dyn GameAgent + Send>)>,
    /// The agent answering the human's decisions in their place.
    pub stand_in: Box<dyn GameAgent + Send>,
    /// Once this says so, the stand-in stops and the human answers their own decisions from
    /// there on (a spec's moment, played live from where its script ends). None keeps the
    /// stand-in to the end.
    pub hand_over: Option<HandOver>,
    /// Both seats follow scripts (a spec's moment, a fixture's board), so neither has the
    /// activations that would do nothing hidden
    /// ([`Profile::hides_pointless`](vellum_engine::Profile)), attackers declared in one pick
    /// (`Profile::group_picks`) nor priority skipped between identical triggers
    /// (`Profile::passes_identical_triggers`): either seat's script may take a decision the
    /// human could, and a moment plays the same seen from either chair.
    pub scripted: bool,
}

impl Prepared<Small> {
    /// `agent` in the seat of a game of two that is not `human`'s: [`Prepared::agents`] for a
    /// prepared game of two.
    pub fn across(
        human: Seat,
        agent: Box<dyn GameAgent + Send>,
    ) -> Vec<(Seat, Box<dyn GameAgent + Send>)> {
        let seat = ([Seat::P0, Seat::P1].into_iter())
            .find(|&seat| seat != human)
            .expect("a game of two has a seat besides the human's");
        vec![(seat, agent)]
    }
}

/// Whether a stand-in should hand the human's decisions back to them ([`Prepared::hand_over`]).
pub type HandOver = Box<dyn Fn() -> bool + Send>;

/// Both seats' views of a prepared review game, in the prepared human's seat order.
pub type ReviewViews = Box<dyn Fn(SessionId, [PlayerView; 2]) + Send>;

/// The view of each update as the seat across the table from the human sees it, sent just
/// before the human's view of the same update ([`Sessions::with_across`]).
pub type AcrossViews = Box<dyn Fn(PlayerView) + Send>;

/// Every agent, in the order a human is offered them.
pub fn agents() -> Vec<AgentView> {
    vellum_search::AGENTS.iter().map(agent_view).collect()
}

/// `agent` as a human is offered it. Its title and description are the messages
/// `agent-<name>-title` and `agent-<name>-description`; an agent with no such message shows the
/// registry's English text as it is.
pub fn agent_view(agent: &vellum_search::AgentInfo) -> AgentView {
    let said = |part: &str, fallback: &str| {
        MessageId::parse(&format!("agent-{}-{part}", agent.name))
            .map_or_else(|| Msg::literal(fallback), |id| Msg::Id(id, Vec::new()))
    };
    AgentView {
        name: agent.name.to_owned(),
        title: said("title", agent.title),
        description: said("description", agent.description),
    }
}
