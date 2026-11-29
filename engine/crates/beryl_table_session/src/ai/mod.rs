//! Runs the local manual-table opponent through ordinary logged table actions.

mod mana;
mod oracle;
mod policy;

use std::collections::BTreeSet;

use beryl_protocol::protocol::{Answer, TablePrompt};
use beryl_table::assist::combat;
use beryl_table::change::{ObjectEdit, TableEdit};
use beryl_table::state::{Phase, Zone};
use beryl_table::{Action, Change, Refusal, Seat, redact};

use self::policy::PositionView;
use crate::publication::PublishedTable;

pub(super) const HUMAN: Seat = Seat(0);
pub(super) const AI: Seat = Seat(1);

/// Calls the publisher after each commit, even if a later action is refused.
pub(super) struct Play<'a, F> {
    table: &'a mut PublishedTable,
    publish: F,
}

#[derive(Debug)]
pub(super) struct Stopped {
    pub refusal: Refusal,
    pub reason: &'static str,
}

type Result<T> = std::result::Result<T, Stopped>;

impl<'a, F: FnMut(&PublishedTable)> Play<'a, F> {
    pub(super) fn new(table: &'a mut PublishedTable, publish: F) -> Self {
        Self { table, publish }
    }

    /// Answer only the computer's opening decisions. The regular opening
    /// resolver records the deal and both keeps for save replay and undo.
    pub(super) fn opening(&mut self) -> Result<()> {
        if matches!(self.prompt(AI), Some(TablePrompt::Choose { .. })) {
            self.answer(AI, Answer::Pick { option: 0 })?;
            self.answer(AI, Answer::Done)?;
        }
        if matches!(self.prompt(AI), Some(TablePrompt::Opening { .. })) {
            self.answer(AI, Answer::Keep)?;
        }
        if self.turn_due() {
            self.opponent_turn()?;
        }
        Ok(())
    }

    pub(super) fn advance(&mut self, pass: bool, with_action: bool) -> Result<()> {
        if self.prompt(HUMAN).is_some() {
            return Err(invalid("Finish the current choice first."));
        }
        if self.prompt(AI).is_some() {
            return self.opening();
        }
        if !self.table.table().game_match.in_game || self.table.table().turn == 0 {
            return Err(invalid("Start a game first."));
        }
        if self.finish_if_lethal()? {
            return Ok(());
        }
        let phase = self.table.table().phase;
        if self.table.table().active == AI {
            self.clear_stack()?;
            if matches!(phase, Phase::DeclareBlockers | Phase::CombatDamage)
                && !self.confirm_damage()?
            {
                return Ok(());
            }
            return self.opponent_turn();
        }
        if phase == Phase::CombatDamage
            || (matches!(phase, Phase::DeclareAttackers | Phase::DeclareBlockers)
                && (!pass || combat::has_declarations(self.table.table())))
        {
            self.clear_stack()?;
            if phase == Phase::DeclareAttackers {
                self.ai_blocks()?;
            }
            return self.confirm_damage().map(|_| ());
        }
        if pass || phase == Phase::End {
            self.clear_stack()?;
            self.commit(HUMAN, &Action::NextTurn {}, "Could not pass the turn.")?;
            return self.opponent_turn();
        }

        let next = next_phase(phase);
        let mut actions = vec![Action::Phase { phase: next }];
        if with_action && next == Phase::Draw && self.table.table().turn != 1 {
            actions.push(Action::Draw {
                seat: HUMAN,
                count: 1,
            });
        }
        self.commit_batch(HUMAN, actions, "Could not advance the phase.")
    }

    fn turn_due(&self) -> bool {
        self.table.table().game_match.in_game
            && self.table.table().turn != 0
            && self.table.table().active == AI
    }

    fn opponent_turn(&mut self) -> Result<()> {
        while self.turn_due() {
            if self.finish_if_lethal()? {
                break;
            }
            match self.table.table().phase {
                Phase::Untap => {
                    let untap = beryl_table::helpers::untap_all(self.table.table(), AI);
                    self.commit_batch(
                        AI,
                        vec![untap, phase(Phase::Upkeep)],
                        "Could not untap the AI's cards.",
                    )?;
                }
                Phase::Upkeep => {
                    self.commit(AI, &phase(Phase::Draw), "Could not advance to draw.")?;
                }
                Phase::Draw => {
                    let mut actions = Vec::new();
                    if self.table.table().turn > 1 {
                        actions.push(Action::Draw { seat: AI, count: 1 });
                    }
                    actions.push(phase(Phase::FirstMain));
                    self.commit_batch(AI, actions, "Could not draw for the AI.")?;
                }
                current @ (Phase::FirstMain | Phase::SecondMain) => {
                    self.main()?;
                    if !self.turn_due() {
                        break;
                    }
                    self.commit(
                        AI,
                        &phase(next_phase(current)),
                        "Could not leave the AI's main phase.",
                    )?;
                }
                Phase::BeginningOfCombat => self.commit(
                    AI,
                    &phase(Phase::DeclareAttackers),
                    "Could not start the AI's attack.",
                )?,
                Phase::DeclareAttackers => {
                    let mut actions = self.position().attackers();
                    actions.push(phase(Phase::DeclareBlockers));
                    self.commit_batch(AI, actions, "Could not declare the AI's attackers.")?;
                    if combat::has_declarations(self.table.table()) || !self.confirm_damage()? {
                        break;
                    }
                }
                Phase::DeclareBlockers | Phase::CombatDamage => break,
                Phase::EndOfCombat => self.commit(
                    AI,
                    &phase(Phase::SecondMain),
                    "Could not finish the AI's combat.",
                )?,
                Phase::End => {
                    self.clear_stack()?;
                    self.commit(AI, &Action::NextTurn {}, "Could not pass the AI's turn.")?;
                }
            }
        }
        Ok(())
    }

    fn main(&mut self) -> Result<()> {
        self.clear_stack()?;
        let mut land_played = self.turn_entries().any(|entry| {
            entry.changes.iter().any(|change| {
                matches!(change,
                Change::Move { from, to, .. }
                    if from.zone == Zone::Hand(AI) && to.zone == Zone::Battlefield)
            })
        });
        while let Some(action) = self.position().main(land_played) {
            if matches!(action, Action::Move { .. }) {
                land_played = true;
                self.commit_batch(AI, vec![action], "The AI's land play was refused.")?;
            } else {
                self.commit(AI, &action, "The AI's spell was refused.")?;
            }
            if !self.turn_due() || self.finish_if_lethal()? {
                break;
            }
        }
        Ok(())
    }

    fn ai_blocks(&mut self) -> Result<()> {
        let mut actions = vec![phase(Phase::DeclareBlockers)];
        if !self.damage_already_confirmed() {
            actions.extend(self.position().blockers());
        }
        self.commit_batch(AI, actions, "The AI's blockers were refused.")
    }

    /// Returns false when the game ended or the player must resolve unknown
    /// combat damage before issuing another confirmation.
    fn confirm_damage(&mut self) -> Result<bool> {
        let actor = self.table.table().active;
        let current = self.table.table().phase;
        if current == Phase::CombatDamage || self.damage_already_confirmed() {
            self.commit(
                HUMAN,
                &phase(Phase::EndOfCombat),
                "Could not finish combat.",
            )?;
        } else if let Some(damage) = combat::damage_actions(self.table.table()) {
            let mut actions = vec![phase(Phase::CombatDamage)];
            actions.extend(damage);
            self.commit_batch(actor, actions, "Combat damage was refused.")?;
        } else {
            self.commit(
                HUMAN,
                &phase(Phase::CombatDamage),
                "Could not advance to damage.",
            )?;
            return Ok(false);
        }
        Ok(!self.finish_if_lethal()?)
    }

    fn damage_already_confirmed(&self) -> bool {
        self.turn_entries().any(|entry| {
            entry.changes.iter().any(|change| {
                matches!(change, Change::SetTable(TableEdit::SetPhase { edit })
                if edit.before == Phase::CombatDamage && edit.after == Phase::EndOfCombat)
            })
        })
    }

    fn clear_stack(&self) -> Result<()> {
        if self.table.table().stack.is_empty() {
            Ok(())
        } else {
            Err(invalid("Clear the stack first."))
        }
    }

    fn turn_entries(&self) -> impl Iterator<Item = &beryl_table::Entry> {
        self.table.log().live_entries().rev().take_while(|entry| {
            !entry
                .changes
                .iter()
                .any(|change| matches!(change, Change::SetTable(TableEdit::SetTurn { .. })))
        })
    }

    fn position(&self) -> PositionView {
        let view = redact::seen_by(self.table.table(), AI);
        let mut new_control = BTreeSet::new();
        for entry in self.turn_entries() {
            for change in &entry.changes {
                let id = match change {
                    Change::Move { id, from, to }
                        if from.zone != Zone::Battlefield && to.zone == Zone::Battlefield =>
                    {
                        *id
                    }
                    Change::SetObject {
                        id,
                        edit: ObjectEdit::Controller(_),
                    } => *id,
                    Change::Create { object, .. } => object.id,
                    _ => continue,
                };
                new_control.insert(id);
            }
        }
        PositionView::from_redacted(&view, &new_control)
    }

    fn finish_if_lethal(&mut self) -> Result<bool> {
        let players = &self.table.table().players;
        let winner = match (players[0].life <= 0, players[1].life <= 0) {
            (false, false) => return Ok(false),
            (false, true) => Some(HUMAN),
            (true, false) => Some(AI),
            (true, true) => None,
        };
        self.finish(winner)?;
        Ok(true)
    }

    fn finish(&mut self, winner: Option<Seat>) -> Result<()> {
        self.commit_batch(
            AI,
            vec![Action::NextGame { winner }],
            "Could not record the game result.",
        )
    }

    fn prompt(&self, seat: Seat) -> Option<&TablePrompt> {
        self.table
            .publication(seat)?
            .view()
            .table
            .as_ref()?
            .prompt
            .as_ref()
    }

    fn answer(&mut self, seat: Seat, answer: Answer) -> Result<()> {
        let committed = self
            .table
            .answer(seat, answer, |_| Ok(()))
            .map_err(|refusal| Stopped {
                refusal,
                reason: "The opening choice was refused.",
            })?;
        if committed {
            (self.publish)(self.table);
        }
        Ok(())
    }

    fn commit_batch(
        &mut self,
        actor: Seat,
        actions: Vec<Action>,
        reason: &'static str,
    ) -> Result<()> {
        self.commit(actor, &Action::Batch { actions }, reason)
    }

    fn commit(&mut self, actor: Seat, action: &Action, reason: &'static str) -> Result<()> {
        let draws = draw_count(action);
        let library = self.table.table().zones[1].library.len();
        self.table
            .apply_host(actor, action)
            .map_err(|refusal| Stopped { refusal, reason })?;
        (self.publish)(self.table);
        // The ordinary manual Draw moves only the available cards. The AI
        // also records the loss when the requested number was larger.
        if draws > library {
            self.finish(Some(HUMAN))?;
        }
        Ok(())
    }
}

fn draw_count(action: &Action) -> usize {
    match action {
        Action::Draw { seat: AI, count } => usize::from(*count),
        Action::Batch { actions } => actions.iter().map(draw_count).sum(),
        _ => 0,
    }
}

fn phase(phase: Phase) -> Action {
    Action::Phase { phase }
}

fn next_phase(current: Phase) -> Phase {
    match current {
        Phase::Untap => Phase::Upkeep,
        Phase::Upkeep => Phase::Draw,
        Phase::Draw => Phase::FirstMain,
        Phase::FirstMain => Phase::BeginningOfCombat,
        Phase::BeginningOfCombat => Phase::DeclareAttackers,
        Phase::DeclareAttackers => Phase::DeclareBlockers,
        Phase::DeclareBlockers => Phase::CombatDamage,
        Phase::CombatDamage => Phase::EndOfCombat,
        Phase::EndOfCombat => Phase::SecondMain,
        Phase::SecondMain => Phase::End,
        Phase::End => Phase::Untap,
    }
}

fn invalid(reason: &'static str) -> Stopped {
    Stopped {
        refusal: Refusal::INVALID,
        reason,
    }
}
