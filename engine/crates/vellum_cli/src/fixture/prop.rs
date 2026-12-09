//! Props: a prompt shape no card asks yet, stood on a board so that the UI has it to draw
//!. The session holds the state of an entry chosen from a catalog and of an amount
//! divided among recipients, and tests both from a decision built by hand
//! (`vellum_session`'s `tests/divisions.rs`); a prop builds the same decision in a board's
//! opening position and records it as the seat's first view would ask it: the prompt as
//! [`Held`] opens it, and each click with the state it leaves. No game takes the answer. The
//! click that answers is followed by the view the board really stopped at, which asks what the
//! game asks there.
//!
//! The seat across the table is shown the same decision as one its opponent is making: the
//! first view of its recording, in which that player is asked something, says they are asked
//! this instead.

use vellum_engine::CardTable;
use vellum_engine::card::{Part, Place, Prompt, Purpose};
use vellum_engine::{
    Bitboard, Decision, DecisionKind, GameTable, Layout, OPTIONS, Observation, Opt, Replay,
    Scratch, Seat, Small, State, Step, next,
};
use vellum_scenario::Scenario;
use vellum_session::prompt::{ClickReply, ClickRequest, Clicked, Held};
use vellum_session::protocol::{Moment, player_view};
use vellum_session::script::{Heard, Screen, Script};
use vellum_session::{DecisionId, GameUpdate, Status, StopsSetting};

/// The player a prop's decision is put to: the first, whose turn a prop's board opens in.
const ASKED: Seat = Seat::P0;

/// Which decision is stood on the board.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Prop {
    /// A color, of the five.
    Color,
    /// Five damage divided among the permanents on the battlefield.
    Divide,
    /// Five counters distributed among the permanents on the battlefield.
    DistributeCounters,
    /// A surveil of the library's top two cards.
    Surveil,
}

/// What a division prop gives out.
const DAMAGE: u8 = 5;

impl Prop {
    pub(super) fn parse(text: &str) -> Result<Prop, String> {
        match text {
            "color" => Ok(Prop::Color),
            "divide" => Ok(Prop::Divide),
            "distribute-counters" => Ok(Prop::DistributeCounters),
            "surveil" => Ok(Prop::Surveil),
            _ => Err(format!("no prop is named {text:?}")),
        }
    }

    /// The decision, in the position `state`.
    fn decision(self, state: &State) -> Result<Decision, String> {
        let numbers = |from: u8, to: u8, prompt: Prompt| {
            let mut offered = <Small as Layout>::Queue::<Opt, OPTIONS>::default();
            for n in from..=to {
                offered
                    .push(Opt::Number(n))
                    .map_err(|_| "too many numbers".to_owned())?;
            }
            Ok::<_, String>(Decision::options(
                ASKED,
                DecisionKind::ChooseObject,
                offered,
                prompt,
            ))
        };
        let divide = |purpose: Purpose| -> Result<Decision, String> {
            let among = (state.battlefield().iter())
                .fold(Bitboard::EMPTY, |all, &slot| all | Bitboard::single(slot));
            let others = u8::try_from(state.battlefield().iter().count())
                .ok()
                .and_then(|recipients| recipients.checked_sub(1))
                .filter(|&others| others < DAMAGE)
                .ok_or("a division prop's board has one to five permanents")?;
            let prompt = Prompt::new(purpose)
                .count(u16::from(DAMAGE))
                .most(u16::from(DAMAGE));
            Ok(numbers(1, DAMAGE - others, prompt)?.about(among))
        };
        match self {
            // A number for each color, in the rules' order.
            Prop::Color => numbers(0, 4, Prompt::new(Purpose::Color)),
            // The decision is about the recipients still to be given a share and offers the
            // shares the first may take: each of the others is left at least one.
            Prop::Divide => divide(Purpose::DivideDamage),
            Prop::DistributeCounters => divide(Purpose::DistributeCounters),
            Prop::Surveil => {
                let mut offered = <Small as Layout>::Queue::<Opt, OPTIONS>::default();
                offered.push(Opt::Done).map_err(|_| "too many options")?;
                for slot in state.library_cards_from_top(ASKED).take(2) {
                    offered
                        .push(Opt::Object(slot))
                        .map_err(|_| "too many options")?;
                }
                let prompt = Prompt::new(Purpose::Surveil)
                    .count(2)
                    .most(2)
                    .places(Place::Graveyard, Place::Top)
                    .part(Part::First);
                Ok(Decision::options(
                    ASKED,
                    DecisionKind::ChooseUpTo,
                    offered,
                    prompt,
                ))
            }
        }
    }
}

/// A prop, the board it stands on and the stops its views are drawn under.
#[derive(Clone, Copy)]
pub(super) struct Standing {
    pub(super) prop: Prop,
    pub(super) board: &'static Scenario,
    pub(super) stops: StopsSetting,
}

/// A prop stood on a board: the position it is asked in, and its prompt as the clicks made so
/// far have left it.
pub(super) struct Stood {
    table: GameTable,
    state: State,
    decision: Decision,
    held: Held,
    /// The decision's name, which a click must give.
    id: DecisionId,
    answered: bool,
}

/// The opening position of `board` played with `cards`, at its first decision, and `prop`'s decision in it.
fn position(
    cards: &'static CardTable,
    prop: Prop,
    board: &'static Scenario,
) -> Result<(GameTable, State, Decision), String> {
    let (table, mut state) = vellum_scenario::position(cards, board).map_err(|e| e.to_string())?;
    let mut scratch = Scratch::new();
    let Step::Decide(_) = next(&mut state, &table, &mut scratch, &mut Replay) else {
        return Err("the board ends before a decision".to_owned());
    };
    if prop == Prop::Surveil {
        let cards = state.library_cards_from_top(ASKED).take(2).collect();
        state.look(&mut scratch.events, ASKED, cards);
    }
    let decision = prop.decision(&state)?;
    Ok((table, state, decision))
}

/// Stands a prop on its board in place of what `stop` asks the first player, the view its
/// recording stopped at with nothing yet played: the view to record in that one's place, and
/// the prop to click.
pub(super) fn stand(
    cards: &'static CardTable,
    Standing { prop, board, stops }: Standing,
    stop: &GameUpdate,
) -> Result<(GameUpdate, Stood), String> {
    let Status::Deciding { decision: asked } = &stop.view.status else {
        return Err("a prop stands where its board's seat is first asked".to_owned());
    };
    let id = asked.id;
    let (table, state, decision) = position(cards, prop, board)?;
    let mut view = player_view(
        &table,
        Observation::new(&state, ASKED),
        Moment::Deciding(id, &decision, None),
        stops,
        &[],
    );
    let held = Held::opening(&view, &state, &table, Some(&decision))
        .ok_or("the session holds no state for the prop's prompt")?;
    if let Status::Deciding { decision } = &mut view.status {
        *decision.prompt = held.view().clone();
    }
    let mut update = stop.clone();
    update.view.status = view.status;
    if prop == Prop::Surveil {
        update.view.objects = view.objects;
        update.view.script = Some(Screen::default().script(&update.view, &Heard::default()));
    }
    let stood = Stood {
        table,
        state,
        decision,
        held,
        id,
        answered: false,
    };
    Ok((update, stood))
}

/// `first`, the first view of a recording from `seat`, across the table from `prop`, saying
/// that the first player is asked its decision; or as it is, with no prop.
pub(super) fn watched(
    cards: &'static CardTable,
    prop: Option<Standing>,
    seat: Seat,
    first: &GameUpdate,
) -> Result<GameUpdate, String> {
    let Some(Standing { prop, board, stops }) = prop else {
        return Ok(first.clone());
    };
    if !matches!(first.view.status, Status::Thinking) {
        return Err(
            "a prop is watched from a first view in which the other player decides".to_owned(),
        );
    }
    let (table, state, decision) = position(cards, prop, board)?;
    let view = player_view(
        &table,
        Observation::new(&state, seat),
        Moment::Thinking {
            resolving: None,
            decision: Some(&decision),
        },
        stops,
        &[],
    );
    let mut update = first.clone();
    update.view.status = view.status;
    if prop == Prop::Surveil {
        update.view.handling = view.handling;
        update.view.script = Some(Screen::default().script(&update.view, &Heard::default()));
    }
    Ok(update)
}

impl Stood {
    /// The prompt's reply to a click, as the session would give it.
    pub(super) fn click(&mut self, request: ClickRequest) -> Result<ClickReply, String> {
        if self.answered {
            return Err("the prop is answered".to_owned());
        }
        if request.decision != self.id || request.revision != self.held.view().revision {
            return Err("a click on another state of the prop".to_owned());
        }
        let (state, table) = (&self.state, &self.table);
        let clicked = (self.held).click(state, table, Some(&self.decision), request.click);
        Ok(match clicked {
            Clicked::Same | Clicked::Changed => ClickReply::Open {
                prompt: Box::new(self.held.view().clone()),
            },
            Clicked::Answers(_) => {
                self.answered = true;
                ClickReply::Answered
            }
            Clicked::PassesOn => return Err("a prop passes nothing on".to_owned()),
        })
    }
}

/// The view the answer to a prop leads to: `stop`, what its board really asks there, as a
/// decision of its own with nothing to play first.
pub(super) fn after(stop: &GameUpdate) -> GameUpdate {
    let mut update = stop.clone();
    if let Status::Deciding { decision } = &mut update.view.status {
        decision.id.seq += 1;
    }
    // No steps, so no timings.
    update.view.script = Some(Script {
        reset: None,
        beats: Vec::new(),
        timing: Vec::new(),
    });
    update
}
