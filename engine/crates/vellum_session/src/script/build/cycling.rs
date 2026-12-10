//! Stages the cycling cue while walking the events of a view.

use super::{Act, AffectTone, Builder, Cause, PlayerView, Side, StackItem, Subject, Told, staging};

impl Builder<'_> {
    /// `making`: the viewer is in the middle of a cast or activation no event announces yet.
    pub(super) fn walk(&mut self, told: &[Told], view: &PlayerView, top: Option<Subject>) {
        let making = staging::making(view);
        let mut moves = self.moves.iter().peekable();
        let mut departed = Vec::new();
        for i in staging::order(self.events, told) {
            while let Some((_, arrives)) = moves.next_if(|(before, _)| *before <= i) {
                self.flush_hidden_showcases();
                self.return_attachments(&mut departed);
                self.stack_move(arrives);
            }
            if !told[i].together {
                self.flush_hidden_showcases();
                self.return_attachments(&mut departed);
                self.open = false;
                self.lift_ahead(i, told);
            }
            if let Cause::Effect {
                entry: Some(subject),
            } = self.causes[i]
            {
                self.cycle(subject);
            }
            self.event(i, told[i]);
            if let Some(step) = super::super::seen::step(view, i, self.causes[i].subject(), top) {
                self.open = false;
                self.emit(step.act, step.cause);
                self.open = false;
            }
            self.note_host_departure(i, &mut departed);
        }
        self.flush_hidden_showcases();
        self.return_attachments(&mut departed);
        for (_, leaves) in moves {
            self.stack_move(leaves);
        }
        if making && let Some(top) = self.table.stack.last().map(super::super::Entry::subject) {
            self.drain(Side::YOU, top, Some(Subject::Player { player: Side::YOU }));
        }
    }

    /// Plays the library cue once as a cycling ability begins to resolve.
    pub(super) fn cycle(&mut self, subject: Subject) {
        let Subject::Ability { id } = subject else {
            return;
        };
        if self.cycled.contains(&id) {
            return;
        }
        let Some(player) = self.table.stack.iter().find_map(|entry| {
            if entry.id != Some(id) {
                return None;
            }
            match entry.item {
                StackItem::Ability {
                    cycling: true,
                    controller,
                    ..
                } => Some(controller),
                _ => None,
            }
        }) else {
            return;
        };
        self.cycled.push(id);
        self.open = false;
        self.emit(
            Act::Affect {
                subject: Subject::Player { player },
                tone: AffectTone::Cycling,
            },
            Some(subject),
        );
        self.open = false;
    }
}
