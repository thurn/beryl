//! [`FakeCliPool`], a [`CliPool`] held in memory for headless dispatch tests.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

use ignite_core::cli::{Hold, Slot};
use ignite_core::ids::SessionId;
use ignite_core::protocol::cli::TranscriptLine;
use ignite_core::protocol::hub::Reservation;
use ignite_core::traits::{Error, Result};

use super::messages::Delivery;
use super::{CliPool, Resume, SessionCheck, lock};

/// A message [`FakeCliPool`] was given.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SentMessage {
    pub session: SessionId,
    pub text: String,
    pub urgent: bool,
}

/// A justiciar session [`FakeCliPool`] was asked to start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JusticiarStart {
    pub app: String,
    pub prompt: String,
    pub model: String,
    pub effort: String,
}

/// A [`CliPool`] held in memory. `begin` names each new session `cli-<app>-<n>` with `n`
/// counting from 1 in hexadecimal, padded to 8 digits, and answers `check` with `Idle` for it;
/// a test sets other answers, slots and holds directly. Like the real pool, a `begin` of a
/// reservation (its ticket and code) that an earlier `begin` took returns that session and
/// records nothing.
#[derive(Debug, Default)]
pub struct FakeCliPool {
    begun: Mutex<Vec<(Reservation, String, Option<String>)>>,
    /// The session each `begin` started, by the reservation's ticket and code.
    taken: Mutex<BTreeMap<(String, String), SessionId>>,
    /// The `resume` of each `begin`, in the same order as `begun`.
    resumes: Mutex<Vec<Option<Resume>>>,
    justiciars: Mutex<Vec<JusticiarStart>>,
    /// `begin` fails with this error while it is set.
    refuse: Mutex<Option<String>>,
    sent: Mutex<Vec<SentMessage>>,
    checks: Mutex<BTreeMap<SessionId, SessionCheck>>,
    slots: Mutex<BTreeMap<String, Vec<Slot>>>,
    holds: Mutex<BTreeMap<String, Hold>>,
    /// Apps no probe has passed for yet, whose slots are not offered.
    unprobed: Mutex<BTreeSet<String>>,
    digests: Mutex<BTreeMap<String, (SessionId, Vec<TranscriptLine>)>>,
    retired: Mutex<Vec<SessionId>>,
}

impl FakeCliPool {
    /// Every `begin` so far: the reservation, model and effort.
    pub fn begun(&self) -> Vec<(Reservation, String, Option<String>)> {
        lock(&self.begun).clone()
    }

    /// The `resume` argument of every `begin` so far, in order.
    pub fn resumes(&self) -> Vec<Option<Resume>> {
        lock(&self.resumes).clone()
    }

    /// Every justiciar session started so far, in order.
    pub fn justiciars(&self) -> Vec<JusticiarStart> {
        lock(&self.justiciars).clone()
    }

    /// Makes every later `begin` fail with `error`, or with `None` succeed again.
    pub fn refuse(&self, error: Option<&str>) {
        *lock(&self.refuse) = error.map(str::to_owned);
    }

    /// Every message so far, in order.
    pub fn sent(&self) -> Vec<SentMessage> {
        lock(&self.sent).clone()
    }

    /// Every session `retire` was asked to retire, in order.
    pub fn retired(&self) -> Vec<SessionId> {
        lock(&self.retired).clone()
    }

    pub fn set_check(&self, session: &SessionId, answer: SessionCheck) {
        lock(&self.checks).insert(session.clone(), answer);
    }

    /// Sets the digest `digest(target)` answers for `target`, a session ID or a ticket.
    pub fn set_digest(&self, target: &str, session: &SessionId, lines: Vec<TranscriptLine>) {
        lock(&self.digests).insert(target.to_owned(), (session.clone(), lines));
    }

    pub fn set_slots(&self, app: &str, slots: Vec<Slot>) {
        lock(&self.slots).insert(app.to_owned(), slots);
    }

    /// Records whether a probe turn has passed for `app`; until one has, its slots are not
    /// offered. Every app counts as probed until this says otherwise.
    pub fn set_probed(&self, app: &str, probed: bool) {
        let mut unprobed = lock(&self.unprobed);
        if probed {
            unprobed.remove(app);
        } else {
            unprobed.insert(app.to_owned());
        }
    }

    /// Puts `hold.app` on `hold`, or with `None` ends `app`'s hold.
    pub fn set_hold(&self, app: &str, hold: Option<Hold>) {
        let mut holds = lock(&self.holds);
        match hold {
            Some(hold) => holds.insert(app.to_owned(), hold),
            None => holds.remove(app),
        };
    }
}

impl CliPool for FakeCliPool {
    fn begin_if(
        &self,
        reservation: &Reservation,
        model: &str,
        effort: Option<&str>,
        resume: Option<&Resume>,
        _fresh: bool,
        admit: &mut dyn FnMut() -> bool,
    ) -> Result<Option<SessionId>> {
        let key = (reservation.ticket.to_string(), reservation.code.clone());
        if let Some(session) = lock(&self.taken).get(&key) {
            return Ok(Some(session.clone()));
        }
        let name = reservation.session.as_str();
        let slot = super::placeholder(&reservation.session);
        let app = reservation
            .provider
            .as_deref()
            .or_else(|| slot.as_ref().map(|(app, _)| app.as_str()))
            .or_else(|| {
                name.strip_prefix("cli-")?
                    .rsplit_once('-')
                    .map(|(app, _)| app)
            })
            .ok_or_else(|| Error::Invalid(format!("{name} has no CLI provider")))?;
        if let Some(error) = lock(&self.refuse).clone() {
            return Err(Error::Io(error));
        }
        if self.held(app).is_some() {
            return Err(Error::Conflict(format!("{app} is on a CLI hold")));
        }
        if !admit() {
            return Ok(None);
        }
        lock(&self.resumes).push(resume.cloned());
        let mut begun = lock(&self.begun);
        begun.push((
            reservation.clone(),
            model.to_owned(),
            effort.map(str::to_owned),
        ));
        let session = if slot.is_some() || !name.starts_with("cli-") {
            SessionId::new(format!("cli-{app}-{:08x}", begun.len()))
                .map_err(|e| Error::Invalid(e.to_string()))?
        } else {
            reservation.session.clone()
        };
        lock(&self.checks).insert(session.clone(), SessionCheck::Idle);
        lock(&self.taken).insert(key, session.clone());
        Ok(Some(session))
    }

    fn message(&self, session: &SessionId, text: &str, urgent: bool) -> Result<Delivery> {
        lock(&self.sent).push(SentMessage {
            session: session.clone(),
            text: text.to_owned(),
            urgent,
        });
        Ok(if urgent {
            Delivery::TurnEnded
        } else {
            Delivery::Queued
        })
    }

    fn check(&self, session: &SessionId) -> SessionCheck {
        lock(&self.checks)
            .get(session)
            .copied()
            .unwrap_or(SessionCheck::Gone)
    }

    fn slots(&self, app: &str) -> Vec<Slot> {
        lock(&self.slots).get(app).cloned().unwrap_or_default()
    }

    /// Records the retirement; the session answers `check` with `Gone` afterwards.
    fn retire(&self, session: &SessionId) -> Result<bool> {
        lock(&self.retired).push(session.clone());
        Ok(lock(&self.checks).remove(session).is_some())
    }

    fn digest(&self, target: &str) -> Result<Option<(SessionId, Vec<TranscriptLine>)>> {
        Ok(lock(&self.digests).get(target).cloned())
    }

    fn held(&self, app: &str) -> Option<Hold> {
        lock(&self.holds).get(app).cloned()
    }

    fn probed(&self, app: &str) -> bool {
        !lock(&self.unprobed).contains(app)
    }

    fn begin_justiciar(
        &self,
        app: &str,
        prompt: &str,
        model: &str,
        effort: &str,
    ) -> Result<SessionId> {
        let mut started = lock(&self.justiciars);
        started.push(JusticiarStart {
            app: app.to_owned(),
            prompt: prompt.to_owned(),
            model: model.to_owned(),
            effort: effort.to_owned(),
        });
        let session = SessionId::new(format!("cli-{app}-j{:07x}", started.len()))
            .map_err(|e| Error::Invalid(e.to_string()))?;
        lock(&self.checks).insert(session.clone(), SessionCheck::Idle);
        Ok(session)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ignite_core::ids::{MachineId, TicketId};

    #[test]
    fn the_fake_begins_sessions_and_answers_checks() {
        let pool = FakeCliPool::default();
        let reservation = Reservation {
            master_blocker: false,
            provider: None,
            ticket: TicketId::new("T.1").unwrap(),
            machine: MachineId::new("m-1").unwrap(),
            session: SessionId::new("cli-claude-slot-1").unwrap(),
            expires_at: "2026-11-20T12:00:00.000Z".parse().unwrap(),
            code: "c0de".to_owned(),
        };
        let session = pool
            .begin(&reservation, "opus", Some("high"), None, false)
            .unwrap();
        assert_eq!(session.as_str(), "cli-claude-00000001");
        assert_eq!(pool.check(&session), SessionCheck::Idle);
        pool.set_check(&session, SessionCheck::Running);
        assert_eq!(pool.check(&session), SessionCheck::Running);
        let stranger = SessionId::new("local_c8470108").unwrap();
        assert_eq!(pool.check(&stranger), SessionCheck::Gone);
        assert!(
            pool.begin(
                &Reservation {
                    session: stranger,
                    code: "other".to_owned(),
                    ..reservation
                },
                "opus",
                None,
                None,
                false
            )
            .is_err()
        );
        pool.message(&session, "Message about T.1: stop", true)
            .unwrap();
        assert!(pool.sent()[0].urgent);
        assert!(pool.slots("claude").is_empty());
        assert!(pool.held("claude").is_none());
    }
}
