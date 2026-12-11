//! The turn step display and the stops sent from its controls.

use std::collections::VecDeque;
use std::convert::Infallible;

use glam::Vec2;
use kit_base::data::{
    flat::Tooltip,
    hud::StepTrack,
    profiles::{Piece, SlotName},
};
use kit_base::geometry::Rect;
use kit_base::tokens::{size, space};
use kit_scene::{Context, Feature, StateUpdate};
use kit_ui::element::{Element, row};
use kit_ui::layout::Layer;
use vellum_protocol::protocol::{DecisionId, SessionId, Side, Step, StepSet, StopsSetting};
use vellum_protocol::script::Turn;

use super::HudIn;
use crate::inspect::Viewed;
use crate::screens::opening;
use game_table::words::Words;

mod view;
pub use view::table_tracks;
use view::{StopTips, game_steps};

/// Where `side`'s desktop step-stop grid lies in logical points, when the profile draws it on
/// the table.
#[must_use]
pub fn bounds(side: Side, profile: game_table::profiles::Profile) -> Option<Rect> {
    profile
        .data()
        .hud
        .table
        .contains(&Piece::StepStops)
        .then(|| {
            let centre = super::players::face_centre(side, profile);
            let width = size::STEPS_WIDTH;
            let height = 2.0 * size::STEP + size::STEP_ROW_GAP;
            Rect {
                x: centre.x - width / 2.0,
                y: centre.y - height / 2.0,
                width,
                height,
            }
        })
}

/// A stop toggle or a press that opens or closes the phone's phase drawer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Message {
    Toggle { step: Step, theirs: bool },
    Open,
    Close,
}

/// Kept between frames so playback can swap in a row without building one.
#[derive(Debug, Default)]
pub struct State {
    pub turn: Option<Turn>,
    ahead: Vec<(Turn, Element)>,
    coming: Vec<Turn>,
    stop_tips: StopTips,
    from: Option<RowsFrom>,
    outstanding: VecDeque<StopsSetting>,
    pending_at: Option<(SessionId, DecisionId)>,
    /// Whether a profile without the stops on its table (the phone's) shows them, after a press
    /// on its phase icon.
    pub open: bool,
}

type RowsFrom = (
    StopsSetting,
    [Vec2; 2],
    Option<Vec2>,
    Option<Viewed>,
    bool,
    bool,
    StepTrack,
    Tooltip,
);
type Lit = (Side, Step, u16);

/// The desktop step row, with stops the player can toggle.
pub struct StepRow;

impl Feature for StepRow {
    const SOURCE: &'static str = file!();

    type State = State;
    type Message = Message;
    type Inputs<'a> = Inputs;
    type ViewKey = (RowsFrom, Option<Lit>);
    type Command = Infallible;
    type Request = Message;

    fn update(
        state: &mut State,
        message: &Message,
        context: &mut Context<'_, Infallible, Message>,
    ) -> bool {
        match message {
            Message::Open => state.open = !state.open,
            Message::Close => state.open = false,
            Message::Toggle { .. } => {}
        }
        context.request(*message);
        false
    }

    fn view_key(_: &State, input: &Inputs) -> Self::ViewKey {
        (input.from(), input.current())
    }

    fn view(state: &State, input: Inputs) -> Element {
        game_steps(&input, &state.stop_tips).unwrap_or_else(row)
    }
}

/// The inputs the desktop step row reads.
#[derive(Clone)]
pub struct Inputs {
    centres: [Vec2; 2],
    /// Where the open stops' panel hangs from, its top right corner, on a profile that keeps the
    /// stops off its table and shows them under its phase button instead (`phase::corner`).
    panel: Option<Vec2>,
    tuning: StepTrack,
    tooltip: Tooltip,
    enabled: bool,
    pub latest: Option<Lit>,
    pub turn: Option<Turn>,
    pub stops: StopsSetting,
    pub viewing: Option<Viewed>,
    pub opening: bool,
    /// Turns the messages of the tooltips into text.
    words: Words,
}

impl Inputs {
    #[must_use]
    pub fn new(input: &HudIn<'_>) -> Self {
        Self::shown(input, false)
    }

    /// The inputs of `input`'s step rows, which show where the profile puts them on the table,
    /// and on any other profile while they are `open` (`State::open`).
    #[must_use]
    pub fn shown(input: &HudIn<'_>, open: bool) -> Self {
        let on_table = input.profile.data().hud.table.contains(&Piece::StepStops);
        let enabled = open || on_table;
        // Resolving a slot on a phone fits the table's camera, so only look it up when it is used.
        let panel = (open && !on_table)
            .then(|| input.profile.slot(SlotName::PhaseIcon))
            .flatten()
            .map(|slot| {
                Vec2::new(
                    slot.rect.x + slot.rect.width,
                    slot.rect.y + slot.rect.height + space::S,
                )
            });
        let centres = if enabled && panel.is_none() {
            [Side::YOU, Side::OPPONENT].map(|side| super::players::face_centre(side, input.profile))
        } else {
            [Vec2::ZERO; 2]
        };
        Self {
            centres,
            panel,
            tuning: input.data.hud.steps,
            tooltip: input.data.flat.tooltip,
            enabled,
            latest: input
                .view
                .map(|view| (view.turn.active, view.turn.step, view.turn.own_number)),
            turn: input.turn,
            stops: input.stops,
            viewing: input.viewing,
            opening: opening::shown(input),
            words: input.words.clone(),
        }
    }

    /// Whether the stops are open in the panel under the phone's phase button, which lies over
    /// part of the table.
    #[must_use]
    pub fn in_panel(&self) -> bool {
        self.panel.is_some() && self.visible()
    }

    #[must_use]
    pub fn visible(&self) -> bool {
        self.latest.is_some() && self.enabled && self.viewing.is_none()
    }

    fn from(&self) -> RowsFrom {
        (
            self.stops,
            self.centres,
            self.panel,
            self.viewing,
            self.opening,
            self.enabled,
            self.tuning,
            self.tooltip,
        )
    }

    fn current(&self) -> Option<Lit> {
        self.turn.map(lit).or(self.latest)
    }
}

fn lit(turn: Turn) -> Lit {
    (turn.active, turn.step, turn.own_number)
}

/// The step row as it appears within the game screen.
#[must_use]
pub fn steps(input: &HudIn<'_>) -> Option<Element> {
    game_steps(&Inputs::new(input), &StopTips::default())
}

/// Synchronizes the settings sent and acknowledged at the open decision.
pub enum SyncStops {
    Receive {
        at: Option<(SessionId, DecisionId)>,
        held: StopsSetting,
    },
    Send {
        held: StopsSetting,
        want: StopsSetting,
    },
}

impl StateUpdate<StepRow> for SyncStops {
    type Output = bool;

    fn apply(self, state: &mut State) -> (bool, bool) {
        let send = match self {
            Self::Receive { at, held } => {
                state.receive(at, held);
                false
            }
            Self::Send { held, want } => state.send(held, want),
        };
        (false, send)
    }
}

/// Prepares the step rows that upcoming turns can show while the game is open.
pub struct Prepare<Coming> {
    pub input: Option<Inputs>,
    pub coming: Coming,
}

impl<Coming: Iterator<Item = Turn>> StateUpdate<StepRow> for Prepare<Coming> {
    type Output = ();

    fn apply(self, state: &mut State) -> (bool, ()) {
        if let Some(input) = self.input {
            state.prepare(&input, self.coming);
        } else {
            state.ahead.clear();
        }
        (false, ())
    }
}

/// Samples the current turn step and replaces the step row if it changed.
pub struct Draw<'a> {
    pub layer: &'a mut Layer,
    pub turn: Option<Turn>,
    pub input: Inputs,
    pub game: bool,
}

impl StateUpdate<StepRow> for Draw<'_> {
    type Output = ();

    fn apply(self, state: &mut State) -> (bool, ()) {
        state.write(self.layer, self.turn, &self.input, self.game);
        (false, ())
    }
}

impl State {
    /// Drops acknowledged settings in send order. An update for a new
    /// decision supersedes requests made at the previous decision.
    fn receive(&mut self, at: Option<(SessionId, DecisionId)>, held: StopsSetting) {
        if self.pending_at != at {
            self.outstanding.clear();
            self.pending_at = at;
        } else if self.outstanding.front() == Some(&held) {
            self.outstanding.pop_front();
        }
    }

    /// A setting different from the latest send or the latest session view
    /// needs a command. Only sent settings awaiting a view are kept here.
    fn send(&mut self, held: StopsSetting, want: StopsSetting) -> bool {
        if self.outstanding.back().copied().unwrap_or(held) == want {
            return false;
        }
        self.outstanding.push_back(want);
        true
    }

    /// Builds each row that an upcoming script will show and that has no
    /// prepared row yet, and drops rows no upcoming script can reach.
    fn prepare(&mut self, input: &Inputs, coming: impl Iterator<Item = Turn>) {
        let from = input.from();
        if self.from != Some(from) {
            self.from = Some(from);
            self.ahead.clear();
        }
        let shown = self.turn.map(lit).or(input.latest);
        self.coming.clear();
        for turn in coming {
            if Some(lit(turn)) != shown && !self.coming.iter().any(|&other| lit(other) == lit(turn))
            {
                self.coming.push(turn);
            }
        }
        self.ahead
            .retain(|&(turn, _)| self.coming.iter().any(|&shown| lit(shown) == lit(turn)));
        for &turn in &self.coming {
            if self.ahead.iter().any(|&(shown, _)| lit(shown) == lit(turn)) {
                continue;
            }
            let variant = Inputs {
                turn: Some(turn),
                ..input.clone()
            };
            if let Some(steps) = game_steps(&variant, &self.stop_tips) {
                self.ahead.push((turn, steps));
            }
        }
    }

    /// Changes just the step row as a script reaches a new turn step.
    fn write(&mut self, layer: &mut Layer, turn: Option<Turn>, input: &Inputs, game: bool) {
        if turn == self.turn {
            return;
        }
        let latest = input.latest;
        let shows = turn.map(lit).or(latest);
        let changed = shows != self.turn.map(lit).or(latest);
        self.turn = turn;
        if !changed || !game {
            return;
        }
        let steps = match self
            .ahead
            .iter()
            .position(|(turn, _)| Some(lit(*turn)) == shows)
        {
            Some(index) => Some(self.ahead.swap_remove(index).1),
            None => game_steps(
                &Inputs {
                    turn,
                    ..input.clone()
                },
                &self.stop_tips,
            ),
        };
        if let Some(steps) = steps {
            layer.replace(steps);
        }
    }
}

/// `set` with `step` added if it was not in it, or taken out if it was, together with the other
/// combat damage step when it is one of the two.
#[must_use]
pub fn toggled(set: StepSet, step: Step) -> StepSet {
    // Combat's two damage steps share one stop, as the web's `STEP_STOPS` has it.
    let group: &[Step] = match step {
        Step::FirstStrikeDamage | Step::CombatDamage => {
            &[Step::FirstStrikeDamage, Step::CombatDamage]
        }
        _ => &[step],
    };
    let mut steps: Vec<Step> = set.steps().map(Step::from).collect();
    if group.iter().any(|step| steps.contains(step)) {
        steps.retain(|held| !group.contains(held));
    } else {
        steps.extend_from_slice(group);
    }
    let steps: Vec<_> = steps.into_iter().map(Into::into).collect();
    StepSet::of(&steps)
}
