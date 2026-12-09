//! Dispatches client requests and records the handles returned to CLI workers.

use std::sync::Arc;

use ignite_core::ids::Handle;
use ignite_core::protocol::client::{Exit, Reply, Request};
use ignite_store::local::cli_verb_results;

use super::{
    CallerProbe, Context, CurrentCommand, Server, Verb, lock, restarting_reply, unknown_verb,
};

impl Server {
    /// Answers one request.
    pub fn handle(&self, req: &Request) -> Reply {
        self.handle_from(req, None)
    }

    /// Answers one request whose client's connection `caller` probes, if it can.
    pub fn handle_from(&self, req: &Request, caller: Option<CallerProbe>) -> Reply {
        self.handle_streaming(req, caller, None)
    }

    /// [`Server::handle_from`], also passing each step of the verb to `progress` as it starts,
    /// until the reply or the handle. `progress` returns false once its client has gone; no
    /// step is passed after that.
    pub fn handle_streaming(
        &self,
        req: &Request,
        caller: Option<CallerProbe>,
        progress: Option<&mut dyn FnMut(&str) -> bool>,
    ) -> Reply {
        self.handle_answering(req, caller, progress, None)
    }

    /// [`Server::handle_streaming`], also passing the verb's handle to `named` before the verb
    /// starts, for a verb that [does work](Verb::blocks_update).
    pub fn handle_answering(
        &self,
        req: &Request,
        caller: Option<CallerProbe>,
        progress: Option<&mut dyn FnMut(&str) -> bool>,
        named: Option<&mut dyn FnMut(&Handle)>,
    ) -> Reply {
        if self.refused_while_draining(&req.verb) {
            return restarting_reply();
        }
        // `alive` is the monitor's probe: answer without locking the local database or touching
        // the disk (tree resolution and emergency checks both lock `self.db`).
        if req.verb == crate::doctor::ALIVE_VERB {
            return match self.registry.get(&req.verb) {
                Some(verb) => verb.run(&self.ctx, req),
                None => unknown_verb(&req.verb),
            };
        }
        let mut ctx = self.ctx.clone();
        ctx.session.clone_from(&req.session);
        ctx.tree = ctx.tree_of_in(&req.cwd, self.db.as_ref().map(|db| lock(db)).as_deref());
        let verb = self
            .registry
            .get(&req.verb)
            .or_else(|| self.late_verb(&req.verb));
        if verb.as_ref().is_none_or(|verb| verb.needs_the_tree_lease())
            && let Some(refusal) = self.refuse_without_lease(&ctx)
        {
            return refusal;
        }
        if verb
            .as_ref()
            .is_some_and(|verb| verb.waits_for_a_held_tree())
            && let Some(refusal) = self.refuse_while_held(&ctx, &req.verb)
        {
            return refusal;
        }
        if self.wait_for_emergency_at_hub && req.verb == "wait" && req.args == ["emergency"] {
            return crate::emergency::Emergencies::wait_at_hub(&ctx, req.wait_s, &|| {
                caller.as_ref().is_some_and(|gone| gone())
            });
        }
        if let Some(emergencies) = &self.emergency
            && let Some(reply) = emergencies.before_verb(self.db.as_ref(), &ctx, req, &|| {
                caller.as_ref().is_some_and(|gone| gone())
            })
        {
            return reply;
        }
        if let Some(refusal) = crate::supervise::duplicate_run_reply(&self.handles, &ctx, req) {
            return refusal;
        }
        if let Some(session) = &req.session {
            lock(&self.commands).insert(
                session.clone(),
                CurrentCommand {
                    verb: req.verb.clone(),
                    arg: req.args.first().cloned(),
                    started_at: ctx.clock.now(),
                    ended_at: None,
                },
            );
        }
        // The worker can end its turn while the command runs. A handle returned later
        // belongs to the turn that asked for the command.
        let cli_turn = ctx
            .session
            .as_ref()
            .filter(|s| s.is_cli() && req.verb != "wait")
            .and_then(|session| {
                let db = self.db.as_ref()?;
                cli_verb_results::active_turn(&lock(db), session.as_str())
                    .inspect_err(|error| {
                        eprintln!("ignite: cannot read the CLI turn of {session}: {error}");
                    })
                    .ok()
                    .flatten()
                    .map(|turn| (db, session, turn))
            });
        let mut reply = match verb {
            None => unknown_verb(&req.verb),
            Some(verb) if verb.keeps_its_own_wait() => verb.run_streaming(&ctx, req, progress),
            Some(verb) => self.run_or_hand_off(verb, &ctx, req, caller, progress, named),
        };
        if let (Some((db, session, turn)), Exit::Running, Some(handle)) =
            (cli_turn, reply.exit, &reply.handle)
            && let Err(error) =
                cli_verb_results::hand_off(&lock(db), handle.as_str(), session.as_str(), turn)
        {
            eprintln!("ignite: cannot record the CLI handoff of {handle}: {error}");
        }
        self.run_hooks(&ctx, req, &mut reply);
        if let Some(session) = &req.session
            && let Some(command) = lock(&self.commands).get_mut(session)
        {
            command.ended_at = Some(ctx.clock.now());
        }
        reply
    }

    /// Runs the verb in a verb process when it is one of those (see `server/process.rs`), else
    /// on a thread of its own. A verb that [does work](Verb::blocks_update) gets its handle
    /// first, which `named` hears.
    fn run_or_hand_off(
        &self,
        verb: Arc<dyn Verb>,
        ctx: &Context,
        req: &Request,
        caller: Option<CallerProbe>,
        progress: Option<&mut dyn FnMut(&str) -> bool>,
        named: Option<&mut dyn FnMut(&Handle)>,
    ) -> Reply {
        if verb.blocks_update() && self.runs_in_process(&req.verb) {
            return self.run_in_process(verb, ctx, req, caller, progress, named);
        }
        let handle = verb.blocks_update().then(|| {
            self.handles.create_for(
                &req.verb,
                ctx.session.as_ref(),
                ctx.tree.as_ref(),
                Some(req),
            )
        });
        if let (Some(handle), Some(named)) = (&handle, named) {
            named(handle);
        }
        self.run_on_thread(verb, ctx, req, caller, progress, handle)
    }
}
