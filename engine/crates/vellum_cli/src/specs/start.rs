//! Starting a moment's game: live from one seat for the page ([`start`], whose game
//! [`prepare`] sets up), or as one shared game publishing both seats for a review
//! ([`start_review`]).

use std::sync::Arc;

use vellum_scenario::Action;
use vellum_search::GameAgent;
use vellum_session::protocol::{
    Candidate, CandidateIndex, DecisionId, GameEvent, ObjectId, PlayerView, Side,
};
use vellum_session::{GameUpdate, Prepared, Seat, Sessions, Status, StopsSetting};

use super::{Moment, View};
use crate::Catalog;
use crate::boards::{self, Scripted, Shared};

/// Where a moment's game stood when it emitted a view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Still being set up: the page never shows it.
    Setup,
    /// Playing out the moment's own actions, which the page animates.
    Play,
    /// Every action taken: the human plays on.
    Live,
}

/// The scenarios whose moments' games panic on their session's thread once their first view
/// is out: a test's stand-in for a script that breaks its checks.
pub static FAULTS: std::sync::Mutex<Vec<&'static str>> = std::sync::Mutex::new(Vec::new());

/// Starts `moment` in its own [`Sessions`], seen from `view`, each view sent to `emit` with the
/// phase it was emitted in. Scripts that fail report to the view's phase as `Live` with the
/// failure.
pub fn start(
    catalog: &'static Catalog,
    moment: &'static Moment,
    view: View,
    emit: impl Fn(GameUpdate, Phase) + Send + Sync + 'static,
) -> Result<(Sessions, Shared), String> {
    start_guarded(catalog, moment, view, None, emit)
}

/// [`start`], the session's thread owning `guard`, if given, which tells of its panic.
pub fn start_guarded(
    catalog: &'static Catalog,
    moment: &'static Moment,
    view: View,
    guard: Option<crate::panics::Guard>,
    emit: impl Fn(GameUpdate, Phase) + Send + Sync + 'static,
) -> Result<(Sessions, Shared), String> {
    let (prepared, shown) = prepare(catalog, moment, view, guard)?;
    let progress = Arc::clone(&shown.progress);
    let sessions = Sessions::new(catalog.cards, None, move |update| {
        let (update, phase) = shown.show(update);
        emit(update, phase);
    })
    .with_combos(catalog.combos);
    sessions
        .start_prepared(prepared)
        .map_err(|e| e.to_string())?;
    Ok((sessions, progress))
}

/// The game of `moment` seen from `view`, set up for a session to start
/// (`Sessions::start_prepared`), and what turns each view that game emits into the one the
/// viewer is shown ([`Shown::show`]). The session's thread owns `guard`, if given, which tells
/// of its panic. [`start`] starts it in sessions of its own; the client's autoplayer starts it
/// in the app's session, on the calling thread.
///
/// # Errors
///
/// When the moment's board cannot be set up, or its scripts name an action the game cannot
/// take.
pub fn prepare(
    catalog: &'static Catalog,
    moment: &'static Moment,
    view: View,
    guard: Option<crate::panics::Guard>,
) -> Result<(Prepared, Shown), String> {
    let progress = Shared::default();
    // An `AdvanceTo` or a `Resolve` holds the scripts rather than being taken.
    let setup = moment
        .board
        .actions
        .iter()
        .filter(|a| !matches!(a, Action::AdvanceTo { .. } | Action::Resolve))
        .count();
    // A trailing `AdvanceTo` holds the hand-over until the game reaches its turn.
    if let Some(Action::AdvanceTo { turn, .. }) =
        moment.board.actions.iter().chain(moment.play).last()
    {
        boards::lock(&progress).until = Some(*turn);
    }
    let (table, state) =
        vellum_scenario::position(catalog.cards, &moment.board).map_err(|e| e.to_string())?;
    let actions = || moment.board.actions.iter().chain(moment.play);
    let agent = |seat: Seat, guard: Option<crate::panics::Guard>| {
        let agent = Scripted::with_actions(actions(), seat, &table, Arc::clone(&progress))?;
        let agent = match guard {
            Some(guard) => agent.guarded(guard),
            None => agent,
        };
        Ok::<_, String>(Box::new(agent) as Box<dyn GameAgent + Send>)
    };
    let handed = Arc::clone(&progress);
    let prepared = Prepared {
        agents: Prepared::across(view.seat(), agent(view.other(), guard)?),
        stand_in: agent(view.seat(), None)?,
        scripted: true,
        hand_over: Some(Box::new(move || boards::lock(&handed).done())),
        table,
        state,
        human: view.seat(),
        stops: StopsSetting::SMART,
    };
    let shown = Shown {
        progress,
        setup,
        first: std::sync::atomic::AtomicBool::new(true),
        name: moment.board.name,
    };
    Ok((prepared, shown))
}

/// What turns each view a moment's game emits into the one its viewer is shown, with the
/// phase the game was in when it emitted it ([`prepare`]).
pub struct Shown {
    progress: Shared,
    /// How many of the board's actions set the moment up before the page shows it.
    setup: usize,
    /// Whether no view has been shown yet.
    first: std::sync::atomic::AtomicBool,
    /// The board's name, which [`FAULTS`] lists.
    name: &'static str,
}

impl Shown {
    /// The view the viewer is shown of `update`, and the phase the game was in when it emitted
    /// it. Call it on the thread that emits, as the game emits each view: the phase is read
    /// from the scripts' progress at that moment.
    pub fn show(&self, update: GameUpdate) -> (GameUpdate, Phase) {
        if !self.first.swap(false, std::sync::atomic::Ordering::Relaxed)
            && FAULTS.lock().unwrap().contains(&self.name)
        {
            panic!("a fault injected into {:?}", self.name);
        }
        // The emitting thread is the one the scripts answer on, so this is the phase the view
        // was made in. Views are published before the stand-in answers, so the hand-over sees
        // the turn this one shows.
        let mut p = boards::lock(&self.progress);
        p.turn = update.view.turn.number;
        let phase = if p.taken < self.setup {
            Phase::Setup
        } else if p.done() {
            Phase::Live
        } else {
            Phase::Play
        };
        drop(p);
        let mut update = update;
        if phase != Phase::Live
            && let Status::Deciding { decision } = &update.view.status
        {
            // A stand-in answers the viewer's decisions until the actions are taken, at once:
            // the viewer watches the game go on through them, each held as long as its events
            // take to follow (the opponent's ability on the stack, read before it resolves), as
            // the app holds the opponent's play. The spell or ability whose resolution asked
            // stays on the stack they watch, on top, where the decision kept it for the one
            // deciding (`DecisionView::resolving`): a view that only plays on has no other
            // word of it, and what draws the table would take it for gone. A decision's view
            // never lists it on the stack (`Table::of`), so it goes on top even when an entry
            // there reads the same: a second trigger of one ability.
            if let Some(resolving) = decision.resolving.clone() {
                update.view.stack.push(resolving);
            }
            update.view.status = Status::Playing;
        }
        (update, phase)
    }
}

/// Run the setup in one shared game, then publish both seats at every manual decision.
pub fn start_review(
    catalog: &'static Catalog,
    moment: &Moment,
    emit: impl Fn([GameUpdate; 2], bool) + Send + 'static,
) -> Result<Sessions, String> {
    let progress = Shared::default();
    let actions = || moment.board.actions.iter().chain(moment.play);
    if let Some(Action::AdvanceTo { turn, .. }) = actions().last() {
        boards::lock(&progress).until = Some(*turn);
    }
    let (table, state) =
        vellum_scenario::position(catalog.cards, &moment.board).map_err(|e| e.to_string())?;
    let agent = |seat| {
        Scripted::with_actions(actions(), seat, &table, Arc::clone(&progress))
            .map(|a| Box::new(a) as Box<dyn GameAgent + Send>)
    };
    let watched = Arc::clone(&progress);
    let sessions = Sessions::new(catalog.cards, None, |_| {});
    sessions
        .start_review(
            Prepared {
                agents: Prepared::across(Seat::P0, agent(Seat::P1)?),
                stand_in: agent(Seat::P0)?,
                scripted: true,
                hand_over: Some(Box::new(move || boards::lock(&watched).done())),
                table,
                state,
                human: Seat::P0,
                stops: StopsSetting::SMART,
            },
            Box::new(move |session, views| {
                let mut p = boards::lock(&progress);
                let live = p.done() && p.failure.is_none();
                p.turn = views[0].turn.number;
                drop(p);
                emit(views.map(|view| GameUpdate { session, view }), live);
            }),
        )
        .map_err(|e| e.to_string())?;
    Ok(sessions)
}

pub fn at_checkpoint(updates: &[GameUpdate; 2], live: bool) -> bool {
    live && updates
        .iter()
        .any(|u| matches!(u.view.status, Status::Deciding { .. } | Status::Over { .. }))
}

pub fn review_position(
    catalog: &'static Catalog,
    moment: &Moment,
) -> Result<([vellum_session::PlayerView; 2], Option<String>), String> {
    use vellum_session::protocol::{GameEvent, Why};

    let (sent, received) = std::sync::mpsc::channel();
    let _sessions = start_review(catalog, moment, move |updates, live| {
        let _ = sent.send((updates, live));
    })?;
    let mut countered = None;
    loop {
        let (updates, live) = received
            .recv_timeout(std::time::Duration::from_secs(5))
            .map_err(|_| "setup never reached a checkpoint".to_owned())?;
        if live {
            let view = &updates[0].view;
            for event in &view.events {
                if let GameEvent::ZoneChange {
                    slot,
                    reason: Why::Counter,
                    ..
                } = *event
                {
                    countered = view
                        .objects
                        .iter()
                        .find(|o| o.slot == slot)
                        .and_then(|o| o.name.clone())
                        .or(countered);
                }
            }
        }
        if at_checkpoint(&updates, live) {
            return Ok((updates.map(|u| u.view), countered));
        }
        if matches!(
            updates[0].view.status,
            Status::Over { .. } | Status::Stopped
        ) {
            return Err("game ended during setup".to_owned());
        }
    }
}

/// Follow the recorded casts only while the game takes them in order. The other seat may
/// take the next legal cast explicitly, by the same decision ID as a click in the game.
pub fn recorded_cast_moves(
    remaining: &mut &'static [Action],
    updates: &[GameUpdate; 2],
) -> [Option<(DecisionId, CandidateIndex)>; 2] {
    if remaining.is_empty() {
        return [None; 2];
    }
    let first = &updates[0].view;
    for event in &first.events {
        if let GameEvent::Cast {
            slot, controller, ..
        } = *event
        {
            let matches = remaining.first().is_some_and(|action| {
                matches!(*action, Action::Cast { player, card, .. }
                    if (player.index() == 0) == (controller == Side::YOU)
                        && named(first, slot, card))
            });
            *remaining = if matches { &remaining[1..] } else { &[] };
        }
    }
    let Some(Action::Cast {
        player,
        card,
        face,
        costs,
    }) = remaining.first().copied()
    else {
        return [None; 2];
    };
    let view = &updates[player.index()].view;
    let Status::Deciding { decision } = &view.status else {
        return [None; 2];
    };
    let mut choices = decision.candidates.iter().enumerate().filter(|(_, c)| {
        matches!(&c.option, Candidate::Cast { slot, face: f, costs: paid, .. }
            if *f == face.get() && paid.iter().copied().eq(costs.indices().map(vellum_engine::card::CastingIx::get)) && named(view, *slot, card))
    });
    let mut moves = [None; 2];
    if let Some((i, _)) = choices.next()
        && choices.next().is_none()
        && let Ok(index) = u16::try_from(i)
    {
        moves[1 - player.index()] = Some((decision.id, CandidateIndex(index)));
    }
    moves
}

fn named(view: &PlayerView, slot: ObjectId, card: &str) -> bool {
    view.objects
        .iter()
        .any(|o| o.slot == slot && o.name.as_deref() == Some(card))
}
