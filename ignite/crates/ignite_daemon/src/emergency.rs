//! The daemon's side of the emergency pause (see `ignite_core::protocol::emergency`).
//!
//! - An incident commander or justiciar runs `ignite emergency declare <ticket>` to set the
//!   flag at the hub. Each daemon hears the flag in its heartbeat reply and keeps it in the local
//!   database across restarts and hub outages.
//! - A full emergency pauses hand-offs and refuses the [heavy verbs](HEAVY_VERBS). With
//!   `--landings-only`, only `land` refuses. Both use exit code 6 ([`Exit::Paused`]). Reads
//!   and running commands continue. To stop a running command, use `ignite stop`.
//! - A full emergency also keeps the daemon's own loops from starting new work: a round of tip
//!   verification, a historical landing attribution, an idle job or an idle prebuild (see
//!   [`Emergencies::pausing_loops`]). Those have no session or ticket an allowance could name.
//! - The declaring session and sessions working its ticket can still run heavy verbs.
//!   The declaring session may grant other tickets exceptions with `ignite emergency allow`.
//! - The flag lapses two hours after it was last declared. `ignite emergency end [<ticket>]`
//!   ends it on every machine, and `ignite emergency clear --local` lifts it on this machine
//!   alone, for an operator stuck behind a flag nobody can end. Resuming hand-offs with
//!   `ignite pool resume --all` does not end it.
//! - `ignite emergency adopt <ticket>` moves the emergency in force onto the caller's own
//!   incident or justiciar ticket, keeping what it pauses, its allowances and how it ends.
//! - `ignite wait emergency` returns when the flag clears, with the all-clear.

use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use rusqlite::Connection;

use ignite_core::ids::{SessionId, TicketId, TreeId};
use ignite_core::protocol::client::{Exit, Reply, Request};
use ignite_core::protocol::emergency::{
    Allowance, Emergency, EmergencyChange, EmergencyHeard, EmergencyScope, HeardFrom,
    ending_refusal,
};
use ignite_core::time::Timestamp;
use ignite_core::traits::Clock;
use ignite_store::local::{pool as settings, trees};

use crate::doctor::{Finding, StatusSection};
use crate::handles::lock;
use crate::server::{Context, Verb};

/// The reply of `ignite wait emergency` once no emergency is in force.
fn all_clear() -> Reply {
    Reply::text(
        Exit::Success,
        "all clear the emergency is over; carry on with your ticket under the normal rules: \
         `ignite sync`, then go on",
    )
}

/// The reply of `ignite wait emergency` when its wait ran out with `emergency` still in force.
fn still_in_force(emergency: &Emergency) -> Reply {
    Reply::text(
        Exit::Running,
        format!(
            "paused   still in emergency {} (declared by {}); run `ignite wait emergency` again",
            emergency.ticket, emergency.session
        ),
    )
}

/// The verbs that start heavy work, which an emergency refuses: they claim a ticket and lease a
/// tree, build, or run checks.
pub const HEAVY_VERBS: &[&str] = &["start", "test", "check", "land", "run", "rebuild", "audit"];

/// The pool setting that holds the last emergency the hub sent, as JSON.
const HEARD: &str = "emergency";
/// The pool setting that holds the declaration time of the emergency lifted on this machine.
const CLEARED: &str = "emergency_cleared_locally";
/// The pool setting that holds when this machine first heard the hub's answer about the
/// emergency, in a heartbeat or a reply to `ignite emergency`. A cloud session never hears one.
const EVER_HEARD: &str = "emergency_first_heard";

/// The longest a waiting thread sleeps before it looks at the clock and its caller again.
const WAIT_SLICE: Duration = Duration::from_secs(1);

#[derive(Default)]
struct State {
    /// The last emergency the hub sent, whether or not it has lapsed since.
    heard: Option<Emergency>,
    /// The `declared_at` of an emergency the operator lifted on this machine.
    cleared: Option<Timestamp>,
    /// Whether [`EVER_HEARD`] is saved, so it is written once.
    ever_heard: bool,
}

/// The emergency as this daemon knows it, shared by the server, the heartbeat and the verbs.
pub struct Emergencies {
    clock: Arc<dyn Clock>,
    db: Option<Mutex<Connection>>,
    state: Mutex<State>,
    changed: Condvar,
}

impl Emergencies {
    /// What the daemon knew before it last stopped, read from `db`; nothing without one.
    pub fn new(clock: Arc<dyn Clock>, db: Option<Connection>) -> Emergencies {
        let mut state = State::default();
        if let Some(conn) = &db {
            state.heard = settings::setting(conn, HEARD)
                .ok()
                .flatten()
                .and_then(|json| serde_json::from_str(&json).ok());
            state.cleared = settings::setting(conn, CLEARED)
                .ok()
                .flatten()
                .and_then(|at| Timestamp::parse(&at).ok());
            state.ever_heard = settings::setting(conn, EVER_HEARD).ok().flatten().is_some();
        }
        Emergencies {
            clock,
            db: db.map(Mutex::new),
            state: Mutex::new(state),
            changed: Condvar::new(),
        }
    }

    fn keep(&self, key: &str, value: Option<&str>) {
        if let Some(db) = &self.db
            && let Err(error) = settings::set_setting(&lock(db), key, value)
        {
            eprintln!("ignite: the emergency was not saved: {error}");
        }
    }

    /// Records what the hub said: the emergency in force, or `None` once it has ended.
    pub fn heard(&self, emergency: Option<Emergency>) {
        let mut state = lock(&self.state);
        if !state.ever_heard {
            state.ever_heard = true;
            self.keep(EVER_HEARD, Some(&self.clock.now().to_string()));
        }
        if state.heard == emergency {
            return;
        }
        let json = emergency
            .as_ref()
            .and_then(|e| serde_json::to_string(e).ok());
        state.heard = emergency;
        drop(state);
        self.keep(HEARD, json.as_deref());
        self.changed.notify_all();
    }

    /// The emergency that has not lapsed, even one lifted on this machine.
    fn current(&self, state: &State) -> Option<Emergency> {
        let now = self.clock.now();
        state.heard.clone().filter(|e| e.active(now))
    }

    fn lifted(state: &State, emergency: &Emergency) -> bool {
        state.cleared == Some(emergency.declared_at)
    }

    /// The emergency that this machine enforces now, if any.
    pub fn in_force(&self) -> Option<Emergency> {
        let state = lock(&self.state);
        self.current(&state).filter(|e| !Self::lifted(&state, e))
    }

    /// The full emergency in force, which keeps the daemon's loops from starting internal
    /// verbs. A landings-only emergency leaves them alone: tip verification is what lets a
    /// landings freeze end.
    pub fn pausing_loops(&self) -> Option<Emergency> {
        self.in_force()
            .filter(|emergency| emergency.scope == EmergencyScope::All)
    }

    /// Lifts the emergency in force on this machine alone, until another is declared. Returns
    /// the one lifted.
    pub fn clear_locally(&self) -> Option<Emergency> {
        let mut state = lock(&self.state);
        let lifted = self.current(&state)?;
        state.cleared = Some(lifted.declared_at);
        drop(state);
        self.keep(CLEARED, Some(&lifted.declared_at.to_string()));
        self.changed.notify_all();
        Some(lifted)
    }

    /// Gives a waiting caller the all-clear or refuses a verb covered by the emergency.
    pub fn before_verb(
        &self,
        db: Option<&Arc<Mutex<Connection>>>,
        ctx: &Context,
        req: &Request,
        left: &dyn Fn() -> bool,
    ) -> Option<Reply> {
        if req.verb == "wait" && req.args == ["emergency"] {
            return Some(self.wait(req.wait_s, left));
        }
        if !HEAVY_VERBS.contains(&req.verb.as_str()) {
            return None;
        }
        let ticket = caller_ticket(db, ctx, req);
        let refusal = self.refusal(&req.verb, req.session.as_ref(), ticket.as_ref());
        if req.verb == "land"
            && let (Some(db), Some(tree), Some(session), Some(ticket)) =
                (db, &ctx.tree, &ctx.session, ticket)
        {
            let frozen = refusal
                .as_ref()
                .is_some_and(|e| e.scope == EmergencyScope::Landings);
            if let Err(error) = trees::set_landing_refused_by_freeze(
                &lock(db),
                tree.as_str(),
                session.as_str(),
                ticket.as_str(),
                frozen,
            ) {
                eprintln!("ignite: the landing attempt for {ticket} was not recorded: {error}");
            }
        }
        refusal.as_ref().map(refusal_reply)
    }

    /// The emergency that refuses this verb from this session and ticket, if any.
    fn refusal(
        &self,
        verb: &str,
        session: Option<&SessionId>,
        ticket: Option<&TicketId>,
    ) -> Option<Emergency> {
        if !HEAVY_VERBS.contains(&verb) {
            return None;
        }
        let emergency = self.in_force()?;
        if (emergency.scope == EmergencyScope::Landings && verb != "land")
            || session == Some(&emergency.session)
            || ticket.is_some_and(|t| emergency.allows(t, verb))
        {
            return None;
        }
        Some(emergency)
    }

    /// Waits up to `wait_s` seconds for the emergency to end, or until the caller has `left`.
    pub fn wait(&self, wait_s: u32, left: &dyn Fn() -> bool) -> Reply {
        let deadline = self.clock.now().plus_seconds(f64::from(wait_s));
        let mut state = lock(&self.state);
        loop {
            let Some(emergency) = self.current(&state).filter(|e| !Self::lifted(&state, e)) else {
                return all_clear();
            };
            let now = self.clock.now();
            if now >= deadline || left() {
                return still_in_force(&emergency);
            }
            let until_lapse = emergency.expires_at().seconds_since(now).max(0.0);
            let slice = WAIT_SLICE.min(Duration::from_secs_f64(until_lapse));
            state = self
                .changed
                .wait_timeout(state, slice)
                .map_or_else(|poisoned| poisoned.into_inner().0, |(guard, _)| guard);
        }
    }

    /// The cloud session's `ignite wait emergency`. A cloud session hears no heartbeat, so this
    /// asks the hub (see [`ctx.hub.emergency_in_force`](ignite_core::traits::Hub)) once a
    /// second instead of waiting on [`Emergencies::heard`]. The replies are those of
    /// [`Emergencies::wait`].
    pub fn wait_at_hub(ctx: &Context, wait_s: u32, left: &dyn Fn() -> bool) -> Reply {
        let deadline = ctx.clock.now().plus_seconds(f64::from(wait_s));
        loop {
            let emergency = match ctx.hub.emergency_in_force() {
                Ok(emergency) => emergency.filter(|e| e.active(ctx.clock.now())),
                Err(error) => {
                    return Reply::text(
                        Exit::Running,
                        format!(
                            "paused   the hub did not say whether an emergency is in force \
                             ({error}); run `ignite wait emergency` again"
                        ),
                    );
                }
            };
            let Some(emergency) = emergency else {
                return all_clear();
            };
            if ctx.clock.now() >= deadline || left() {
                return still_in_force(&emergency);
            }
            std::thread::sleep(WAIT_SLICE);
        }
    }

    /// The lines `ignite status` shows: nothing outside an emergency.
    pub fn lines(&self) -> Vec<String> {
        let state = lock(&self.state);
        let Some(emergency) = self.current(&state) else {
            return Vec::new();
        };
        let mut lines = vec![self.describe(&emergency)];
        if !emergency.allowed.is_empty() {
            let allowed: Vec<String> = emergency.allowed.iter().map(allowance).collect();
            lines.push(format!("allowed {}", allowed.join(", ")));
        }
        if Self::lifted(&state, &emergency) {
            lines.push("lifted on this machine by `ignite emergency clear --local`".to_owned());
        }
        lines
    }

    /// `doctor`'s finding during an emergency.
    pub fn finding(&self) -> Option<Finding> {
        let emergency = self.in_force()?;
        Some(Finding::warning(
            "emergency",
            self.describe(&emergency),
            "wait with `ignite wait emergency`. If the declaring session is gone, \
             `ignite emergency clear --local` lifts it on this machine.",
        ))
    }

    fn describe(&self, emergency: &Emergency) -> String {
        let now = self.clock.now();
        format!(
            "{}, declared by {} on {} {} ago, pauses {}, lapses in {} unless renewed",
            emergency.ticket,
            emergency.session,
            emergency.machine,
            span(now.seconds_since(emergency.declared_at)),
            paused_work(emergency.scope),
            span(emergency.expires_at().seconds_since(now)),
        )
    }
}

pub(crate) fn refusal_reply(emergency: &Emergency) -> Reply {
    Reply::text(
        Exit::Paused,
        format!(
            "paused   emergency {} (declared by {}) pauses {}. `ignite wait \
             emergency` returns when it ends. Commands already running continue.",
            emergency.ticket,
            emergency.session,
            paused_work(emergency.scope)
        ),
    )
}

fn paused_work(scope: EmergencyScope) -> &'static str {
    match scope {
        EmergencyScope::All => "heavy verbs and worker hand-offs",
        EmergencyScope::Landings => "landings only",
    }
}

fn allowance(allowance: &Allowance) -> String {
    match &allowance.verb {
        Some(verb) => format!("{} ({verb})", allowance.ticket),
        None => allowance.ticket.to_string(),
    }
}

/// `seconds` as `5 min` or `1 h 20 min`.
fn span(seconds: f64) -> String {
    let minutes = (seconds.max(0.0) / 60.0).round() as u64;
    if minutes < 60 {
        format!("{minutes} min")
    } else {
        format!("{} h {} min", minutes / 60, minutes % 60)
    }
}

/// The ticket the request works on, for the exemptions: the one `start` names, or the one the
/// tree it comes from holds.
fn caller_ticket(
    db: Option<&Arc<Mutex<Connection>>>,
    ctx: &Context,
    req: &Request,
) -> Option<TicketId> {
    if req.verb == "start" {
        let named = req.args.iter().find(|a| !a.starts_with('-'))?;
        return TicketId::new(named.as_str()).ok();
    }
    let tree = trees::get(&lock(db?), ctx.tree.as_ref()?.as_str()).ok()??;
    TicketId::new(tree.ticket?).ok()
}

/// What the emergency check of a landing found (see [`refusing_landing`]).
pub(crate) enum PushCheck {
    /// No emergency refuses the landing; this is what the check heard.
    Clear(EmergencyHeard),
    /// An emergency in force refuses the landing.
    Refused(Emergency),
    /// The hub did not answer and this machine has never heard from it about an emergency,
    /// so nobody can say whether one is in force. The text is the hub's error.
    Unknown(String),
}

/// Whether an emergency refuses a landing of `ticket` by `session`, asked when the landing
/// starts and again just before it pushes.
///
/// The emergency is checked when `ignite land` starts (see [`Emergencies::before_verb`]), but a
/// gate can run for an hour after that. On 2026-12-04 four landings that a landings-only
/// emergency did not allow reached `staging` after it was declared, one of them from a gate
/// that had started an hour and a half before. So the landing asks again once it holds the
/// staging lease. It asks the hub, because the landing runs in a verb process that hears no
/// heartbeat, and a cloud session hears none at all. An emergency lifted on this machine with
/// `ignite emergency clear --local` refuses nothing here either.
///
/// When the hub cannot answer, a fleet machine uses the emergency its heartbeats last brought,
/// kept in `db`. A machine that has never heard one, which is every cloud session, cannot know,
/// so the landing is refused as [`PushCheck::Unknown`]: before this, such a landing went ahead
/// as if no emergency were in force.
///
/// A refused landing is recorded on the ticket tree's lease as a refusal at the start is, so a
/// release of the ticket during a landings freeze keeps its saved branch for a retry.
pub(crate) fn refusing_landing(
    ctx: &Context,
    db: Option<&Mutex<Connection>>,
    tree: &TreeId,
    session: &SessionId,
    ticket: &TicketId,
) -> PushCheck {
    let at = ctx.clock.now();
    let (from, heard) = match ctx.hub.emergency_in_force() {
        Ok(emergency) => (HeardFrom::Hub, emergency),
        Err(error) => {
            let kept = db.and_then(|db| {
                let conn = lock(db);
                let ever = settings::setting(&conn, EVER_HEARD).ok().flatten()?;
                let heard = settings::setting(&conn, HEARD)
                    .ok()
                    .flatten()
                    .and_then(|json| serde_json::from_str::<Emergency>(&json).ok());
                Some((ever, heard))
            });
            let Some((_, heard)) = kept else {
                return PushCheck::Unknown(error.to_string());
            };
            eprintln!(
                "ignite: the hub did not say whether an emergency is in force, so the landing \
                 uses the one the last heartbeat brought: {error}"
            );
            (HeardFrom::Heartbeat, heard)
        }
    };
    let Some(emergency) = heard.filter(|e| e.active(at)) else {
        return PushCheck::Clear(EmergencyHeard {
            at,
            from,
            emergency: None,
        });
    };
    let cleared = db.and_then(|db| {
        settings::setting(&lock(db), CLEARED)
            .ok()
            .flatten()
            .and_then(|at| Timestamp::parse(&at).ok())
    });
    if cleared == Some(emergency.declared_at)
        || !emergency.refuses_landing(Some(session), Some(ticket))
    {
        return PushCheck::Clear(EmergencyHeard {
            at,
            from,
            emergency: Some(emergency),
        });
    }
    if let Some(db) = db
        && let Err(error) = trees::set_landing_refused_by_freeze(
            &lock(db),
            tree.as_str(),
            session.as_str(),
            ticket.as_str(),
            emergency.scope == EmergencyScope::Landings,
        )
    {
        eprintln!("ignite: the refused landing of {ticket} was not recorded: {error}");
    }
    PushCheck::Refused(emergency)
}

/// The emergency this machine enforces at `now`, read from the local database `db`, where
/// [`Emergencies`] keeps what the hub last sent and whether it was lifted here. Code that holds
/// the database but not the [`Emergencies`] reads it this way: the build slots
/// (`crate::trees`) and the core queue's placing of a command (`crate::supervise`).
pub fn in_force_in(db: &Connection, now: Timestamp) -> Option<Emergency> {
    let heard: Emergency = serde_json::from_str(&settings::setting(db, HEARD).ok()??).ok()?;
    let cleared = settings::setting(db, CLEARED)
        .ok()
        .flatten()
        .and_then(|at| Timestamp::parse(&at).ok());
    (heard.active(now) && cleared != Some(heard.declared_at)).then_some(heard)
}

/// Saves `emergency` in `db` as though the hub had just sent it, for tests of code that reads
/// it with [`in_force_in`].
#[cfg(test)]
pub(crate) fn keep_in(db: &Connection, emergency: &Emergency) {
    let json = serde_json::to_string(emergency).unwrap();
    settings::set_setting(db, HEARD, Some(&json)).unwrap();
}

/// The emergency section of `ignite status`.
pub struct EmergencySection(pub Arc<Emergencies>);

impl StatusSection for EmergencySection {
    fn title(&self) -> &'static str {
        "emergency"
    }

    fn lines(&self) -> Vec<String> {
        self.0.lines()
    }
}

/// The ticket that `--emergency <ticket>` or `--emergency=<ticket>` names among `words`, which
/// says the caller means to end that emergency. `Err` is the refusal for a flag without a
/// ticket.
pub fn named_emergency(words: &[&str]) -> Result<Option<TicketId>, String> {
    let mut named = None;
    let mut rest = words.iter();
    while let Some(word) = rest.next() {
        let value = if *word == "--emergency" {
            rest.next().copied()
        } else {
            word.strip_prefix("--emergency=")
        };
        if *word == "--emergency" || word.starts_with("--emergency=") {
            let ticket = value
                .and_then(|v| TicketId::new(v).ok())
                .ok_or_else(|| "failed   `--emergency` needs the emergency's ticket".to_owned())?;
            named = Some(ticket);
        }
    }
    Ok(named)
}

/// `ignite emergency [declare <ticket> [--landings-only] | allow <ticket> [<verb>] | adopt
/// <ticket> | end [<ticket>] | clear --local [--emergency <ticket>]]`.
pub struct EmergencyVerb(pub Arc<Emergencies>);

const USAGE: &str = "usage    ignite emergency [declare <ticket> [--landings-only] | allow \
                     <ticket> [<verb>] | adopt <ticket> | end [<ticket>] | history | clear \
                     --local [--emergency <ticket>]]";

/// `ignite emergency history`: the hub's latest changes to the emergency, one per line.
fn history(ctx: &Context) -> Reply {
    match ctx.hub.emergency_history() {
        Ok(history) if history.events.is_empty() => Reply::text(
            Exit::Success,
            "none     the hub has kept no change to the emergency",
        ),
        Ok(history) => {
            let lines: Vec<String> = history
                .events
                .iter()
                .map(|e| {
                    let ticket = e.ticket.as_ref().map_or("-", |t| t.as_str());
                    let session = e.session.as_ref().map_or("-", |s| s.as_str());
                    format!("{}  {:<8} {ticket} by {session} {}", e.at, e.kind, e.detail)
                        .trim_end()
                        .to_owned()
                })
                .collect();
            Reply::text(Exit::Success, lines.join("\n"))
        }
        Err(error) => Reply::text(
            crate::dispatchd::hub_exit(&error),
            format!("failed   {error}"),
        ),
    }
}

impl Verb for EmergencyVerb {
    fn name(&self) -> &'static str {
        "emergency"
    }

    fn needs_the_tree_lease(&self) -> bool {
        false
    }

    fn blocks_update(&self) -> bool {
        false
    }

    fn run(&self, ctx: &Context, req: &Request) -> Reply {
        let words: Vec<&str> = req.args.iter().map(String::as_str).collect();
        match words.as_slice() {
            [] => self.show(),
            ["history"] => history(ctx),
            ["declare", ticket, "--landings-only"] | ["declare", "--landings-only", ticket] => {
                self.declare(ctx, req, ticket, EmergencyScope::Landings)
            }
            ["declare", ticket] => self.declare(ctx, req, ticket, EmergencyScope::All),
            ["allow", ticket, verb @ ..] if verb.len() <= 1 => {
                self.allow(ctx, req, ticket, verb.first().copied())
            }
            ["adopt", ticket] => self.adopt(ctx, req, ticket),
            ["end"] => self.end(ctx, req, None),
            ["end", ticket] => self.end(ctx, req, Some(ticket)),
            ["clear", rest @ ..] if rest.contains(&"--local") => self.clear(ctx, req, rest),
            _ => Reply::text(Exit::Usage, USAGE),
        }
    }
}

impl EmergencyVerb {
    fn show(&self) -> Reply {
        let lines = self.0.lines();
        if lines.is_empty() {
            return Reply::text(Exit::Success, "none     no emergency is in force");
        }
        Reply::text(Exit::Success, lines.join("\n"))
    }

    /// Lifts the emergency on this machine, unless it was declared on a ticket the caller does
    /// not hold and does not name with `--emergency`.
    fn clear(&self, ctx: &Context, req: &Request, words: &[&str]) -> Reply {
        let named = match named_emergency(words) {
            Ok(named) => named,
            Err(refusal) => return Reply::text(Exit::Usage, refusal),
        };
        if let Some(current) = self.0.in_force() {
            let caller = ctx.session.as_ref().or(req.session.as_ref());
            let holds = caller.is_some()
                && ctx
                    .hub
                    .ticket(&current.ticket)
                    .is_ok_and(|detail| detail.ticket.session.as_ref() == caller);
            if let Some(refusal) = ending_refusal(&current, caller, holds, named.as_ref()) {
                return Reply::text(Exit::Usage, refusal);
            }
        }
        match self.0.clear_locally() {
            Some(lifted) => Reply::text(
                Exit::Success,
                format!(
                    "lifted   emergency {} on this machine only; other machines still enforce \
                     it until a session runs `ignite emergency end`",
                    lifted.ticket
                ),
            ),
            None => Reply::text(Exit::Success, "none     no emergency is in force"),
        }
    }

    fn change(&self, ctx: &Context, change: &EmergencyChange) -> Result<Emergency, Reply> {
        match ctx.hub.emergency(change) {
            Ok(Some(emergency)) => {
                self.0.heard(Some(emergency.clone()));
                Ok(emergency)
            }
            Ok(None) => Err(Reply::text(
                Exit::Usage,
                "failed   the hub kept no emergency",
            )),
            Err(error) => Err(Reply::text(
                crate::dispatchd::hub_exit(&error),
                format!("failed   {error}"),
            )),
        }
    }

    fn declare(&self, ctx: &Context, req: &Request, ticket: &str, scope: EmergencyScope) -> Reply {
        let Some(session) = ctx.session.clone().or_else(|| req.session.clone()) else {
            return Reply::text(
                Exit::Usage,
                "failed   only a session can declare an emergency: set IGNITE_SESSION",
            );
        };
        let Ok(ticket) = TicketId::new(ticket) else {
            return Reply::text(Exit::Usage, format!("failed   not a ticket: {ticket}"));
        };
        let change = EmergencyChange::Declare {
            ticket,
            session,
            machine: ctx.machine.clone(),
            scope,
        };
        let emergency = match self.change(ctx, &change) {
            Ok(emergency) => emergency,
            Err(reply) => return reply,
        };
        Reply::text(
            Exit::Success,
            format!(
                "declared emergency {} pauses {} across the fleet\nlapses   {} unless you \
                 declare it again\nends     `ignite emergency end`",
                emergency.ticket,
                paused_work(emergency.scope),
                emergency.expires_at()
            ),
        )
    }

    /// Moves the emergency in force onto `ticket`, which the caller must hold.
    fn adopt(&self, ctx: &Context, req: &Request, ticket: &str) -> Reply {
        let Some(session) = ctx.session.clone().or_else(|| req.session.clone()) else {
            return Reply::text(
                Exit::Usage,
                "failed   only a session can adopt an emergency: set IGNITE_SESSION",
            );
        };
        let Ok(ticket) = TicketId::new(ticket) else {
            return Reply::text(Exit::Usage, format!("failed   not a ticket: {ticket}"));
        };
        let before = self.0.in_force();
        let change = EmergencyChange::Adopt {
            ticket,
            session,
            machine: ctx.machine.clone(),
        };
        let emergency = match self.change(ctx, &change) {
            Ok(emergency) => emergency,
            Err(reply) => return reply,
        };
        let from = before.map_or_else(String::new, |before| format!(" from {}", before.ticket));
        let ends = match emergency.until_master_holds {
            Some(since) => {
                format!("by itself once `master` holds every landing made before {since}")
            }
            None => format!("at {} unless you declare it again", emergency.expires_at()),
        };
        Reply::text(
            Exit::Success,
            format!(
                "adopted  emergency{from} onto {}; it pauses {} and keeps its allowances\nends     \
                 {ends}, or with `ignite emergency end`",
                emergency.ticket,
                paused_work(emergency.scope)
            ),
        )
    }

    /// Ends the emergency on every machine, unless it was declared on a ticket the caller does
    /// not hold and does not name.
    fn end(&self, ctx: &Context, req: &Request, ticket: Option<&str>) -> Reply {
        let named = match ticket.map(TicketId::new) {
            None => None,
            Some(Ok(ticket)) => Some(ticket),
            Some(Err(_)) => {
                return Reply::text(
                    Exit::Usage,
                    format!("failed   not a ticket: {}", ticket.unwrap_or_default()),
                );
            }
        };
        let before = self.0.in_force();
        let change = EmergencyChange::End {
            session: ctx.session.clone().or_else(|| req.session.clone()),
            ticket: named,
        };
        match ctx.hub.emergency(&change) {
            Ok(after) => {
                let ended = after.is_none();
                self.0.heard(after);
                match before {
                    Some(before) if ended => Reply::text(
                        Exit::Success,
                        format!("ended    emergency {} on every machine", before.ticket),
                    ),
                    _ => Reply::text(Exit::Success, "none     no emergency is in force"),
                }
            }
            Err(ignite_core::traits::Error::Conflict(refusal)) => {
                Reply::text(Exit::Conflict, refusal)
            }
            Err(error) => Reply::text(
                crate::dispatchd::hub_exit(&error),
                format!("failed   {error}"),
            ),
        }
    }

    fn allow(&self, ctx: &Context, req: &Request, ticket: &str, verb: Option<&str>) -> Reply {
        let Some(session) = ctx.session.clone().or_else(|| req.session.clone()) else {
            return Reply::text(
                Exit::Usage,
                "failed   only the declaring session can grant allowances",
            );
        };
        if let Some(verb) = verb
            && !HEAVY_VERBS.contains(&verb)
        {
            let heavy = HEAVY_VERBS.join(", ");
            return Reply::text(
                Exit::Usage,
                format!("failed   {verb} is never refused; name one of {heavy}"),
            );
        }
        let Ok(ticket) = TicketId::new(ticket) else {
            return Reply::text(Exit::Usage, format!("failed   not a ticket: {ticket}"));
        };
        let allowance = Allowance {
            ticket,
            verb: verb.map(str::to_owned),
        };
        let change = EmergencyChange::Allow {
            session,
            allowance: allowance.clone(),
        };
        match self.change(ctx, &change) {
            Ok(_) => Reply::text(
                Exit::Success,
                format!(
                    "allowed  {} during the emergency",
                    self::allowance(&allowance)
                ),
            ),
            Err(reply) => reply,
        }
    }
}

#[cfg(test)]
#[path = "emergency_tests.rs"]
mod tests;
