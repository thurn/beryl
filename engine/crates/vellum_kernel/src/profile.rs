//! Restriction profiles: which decisions are offered, and the budgets (architecture §12.3,
//! §15).
//!
//! Implements: none. Configures search budgets and which decisions the engine offers.

use std::hash::{Hash, Hasher};

use vellum_card::TurnStep;

use crate::ids::Seat;
use crate::player_set::PlayerSet;
use crate::turn::Turn;

/// Where players get priority as a decision.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Stops {
    /// Every priority with a legal action is a decision (§7.2).
    Exact,
    /// Priority only at the smart stops (§15, decision D18); elsewhere both players pass
    /// silently.
    Smart,
    /// As `Exact`, and a question with one answer is a decision too rather than answered
    /// silently, for a caller that records every answer: the scenario trace, whose oracles
    /// must script the answers Vellum takes for granted (§17.2). Passing priority when it is
    /// all a player can do stays silent.
    Forced,
}

/// The steps where a player gets priority as a decision under the smart stops while the stack
/// is empty, on their own turns and on their opponent's: the smart stops' steps by default
/// (§15), which a human may change, as an Arena player sets phase stops. A stop in the declare
/// attackers or declare blockers step holds only once creatures attack, as a player gets no
/// priority in a combat that has no attack to answer
/// (see [CR 508.8](https://yawgatog.com/resources/magic-rules/#R5088): "If no creatures are
/// declared as attackers or put onto the battlefield attacking, skip the declare blockers and
/// combat damage steps").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct StepStops {
    /// One bit per step of the player's own turns, by [`TurnStep`] order.
    own: u16,
    /// One bit per step of the opponent's turns.
    theirs: u16,
}

impl StepStops {
    /// No step: priority only while the stack holds something.
    pub const NONE: StepStops = StepStops { own: 0, theirs: 0 };
    /// The smart stops' steps (§15): "their own main phases, after attackers and after
    /// blockers are declared, the opponent's end step".
    pub const SMART: StepStops = StepStops {
        own: bit(TurnStep::PrecombatMain)
            | bit(TurnStep::DeclareAttackers)
            | bit(TurnStep::DeclareBlockers)
            | bit(TurnStep::PostcombatMain),
        theirs: bit(TurnStep::DeclareAttackers)
            | bit(TurnStep::DeclareBlockers)
            | bit(TurnStep::End),
    };

    /// Whether the player stops in `step` of their own turn (`own`) or their opponent's.
    #[inline]
    pub const fn has(self, step: TurnStep, own: bool) -> bool {
        (if own { self.own } else { self.theirs }) & bit(step) != 0
    }

    /// These stops, with `step` of the player's own turns (`own`) or their opponent's a stop
    /// or not (`on`).
    #[must_use]
    pub const fn with(self, step: TurnStep, own: bool, on: bool) -> StepStops {
        const fn set(bits: u16, step: TurnStep, on: bool) -> u16 {
            if on {
                bits | bit(step)
            } else {
                bits & !bit(step)
            }
        }
        if own {
            StepStops {
                own: set(self.own, step, on),
                theirs: self.theirs,
            }
        } else {
            StepStops {
                own: self.own,
                theirs: set(self.theirs, step, on),
            }
        }
    }

    /// Whether a player who is the active player (`active`) or not stops in `step` with the
    /// stack empty, with creatures attacking (`attacking`, asked only for a combat step).
    #[inline]
    pub fn stops_in(self, step: TurnStep, active: bool, attacking: impl FnOnce() -> bool) -> bool {
        self.has(step, active)
            && (!matches!(step, TurnStep::DeclareAttackers | TurnStep::DeclareBlockers)
                || attacking())
    }
}

/// [`StepStops`]' bit for `step`.
const fn bit(step: TurnStep) -> u16 {
    1 << step.index()
}

/// The budgets whose exhaustion is `Outcome::Stalled` (architecture §12.3).
///
/// `decisions_per_turn` counts every decision of the turn, both those offered to a player and
/// those the engine answers silently (a lone candidate, or priority away from a stop), so a
/// run of silent decisions with nothing resolving is bounded too. A pass the engine makes
/// without listing the options at all, because the player has no stop there, is not a decision
/// and is not counted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Limits {
    pub decisions_per_turn: u16,
    pub turns: u16,
    pub state_based_iterations: u8,
}

impl Limits {
    /// The budgets of search and rollouts, which stop a runaway line.
    pub const DEFAULT: Limits = Limits {
        decisions_per_turn: 500,
        turns: 200,
        state_based_iterations: 32,
    };
    /// The budgets of a player game: decisions and turns as many as their counters hold, since
    /// a human repeating a loop by hand can always concede. State-based iterations keep the
    /// default: an endless mandatory loop is a rules draw, which needs a loop check rather than
    /// a bigger budget.
    ///
    /// See [CR 104.4b](https://yawgatog.com/resources/magic-rules/#R1044b): "If a game that's not
    /// using the limited range of influence option ... somehow enters a 'loop' of mandatory
    /// actions, repeating a sequence of events with no way to stop, the game is a draw."
    pub const PLAYER: Limits = Limits {
        decisions_per_turn: u16::MAX,
        turns: u16::MAX,
        ..Limits::DEFAULT
    };

    /// The budgets search plays under below a position at turn `turn` with `decisions` already
    /// offered this turn: the defaults, or, where a player game has gone past one, that much room
    /// again from where it stands, so search is not stalled before it plays.
    #[must_use]
    #[inline]
    pub const fn search(turn: u16, decisions: u16) -> Limits {
        let d = Limits::DEFAULT;
        Limits {
            // Budgets saturate at `u16::MAX` rather than wrapping past the limit.
            decisions_per_turn: if decisions < d.decisions_per_turn {
                d.decisions_per_turn
            } else {
                decisions.saturating_add(d.decisions_per_turn)
            },
            turns: if turn < d.turns {
                d.turns
            } else {
                turn.saturating_add(d.turns)
            },
            ..d
        }
    }
}

/// A turn and step where the active player's first priority is a decision even when passing
/// is all they can do, so a caller can stop the game where the engine would otherwise pass
/// silently. The scenario runner uses one to advance to a step (architecture §17.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Breakpoint {
    pub turn: u16,
    pub step: TurnStep,
}

/// How mana payments are chosen (architecture §10, decision D7).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Payment {
    /// Among plans that differ only in which sources are tapped, the one that keeps the most
    /// of the player's other costs payable; plans that differ in what they consume are a
    /// decision. For tree nodes, rollouts and the exact profile alike.
    KeepMostPayable,
    /// Tap the least flexible sources that pay, and offer nothing: cheaper, but no profile
    /// selects it, rollouts included; tests and the reference check run it.
    Greedy,
    /// Every tap and every floating mana spent is a decision, and mana abilities may be
    /// activated on their own: the `manual_mana` flag, for a human who wants it.
    Manual,
}

/// A restriction of the decision surface plus budgets. Every profile is sound: any line it
/// produces is a legal line of the real game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Profile {
    pub stops: Stops,
    /// The one seat, if any, whose steps under the smart stops are not
    /// [`StepStops::SMART`], and its steps: a human's own choice of stops
    /// ([`Profile::step_stops`]).
    pub custom_stops: Option<(Seat, StepStops)>,
    pub limits: Limits,
    pub breakpoint: Option<Breakpoint>,
    pub payment: Payment,
    /// The player, if any, whose every priority is a decision, even when passing is all they
    /// can do: a human under full control, as on Arena, who sees each step and each spell
    /// they receive priority over. A player receives priority whether or not they can act;
    /// for everyone else the engine answers a lone pass silently (§7.2).
    ///
    /// - see [CR 117.3a](https://yawgatog.com/resources/magic-rules/#R1173a): "The active player
    ///   receives priority at the beginning of most steps and phases".
    /// - see [CR 117.3c](https://yawgatog.com/resources/magic-rules/#R1173c): "If a player has
    ///   priority when they cast a spell, activate an ability, or take a special action, that
    ///   player receives priority afterward."
    /// - see [CR 117.3d](https://yawgatog.com/resources/magic-rules/#R1173d): "If a player has
    ///   priority and chooses not to take any actions, that player passes. ... the next
    ///   player in turn order receives priority."
    pub full_control: Option<Seat>,
    /// The player, if any, whose target for a spell they cast or an ability they activate is
    /// a decision even when only one is legal: a human, who chooses it on the board, as an
    /// Arena player clicks it, and may take a cast begun at their priority back rather than
    /// aim it at their own permanent. The engine otherwise announces a lone legal target
    /// silently (§7.2).
    ///
    /// - see [CR 601.2c](https://yawgatog.com/resources/magic-rules/#R6012c): "The player
    ///   announces their choice of an appropriate object or player for each target the spell
    ///   requires."
    /// - see [CR 601.2](https://yawgatog.com/resources/magic-rules/#R6012): if the casting cannot
    ///   be completed, "the casting of the spell is illegal; the game returns to the moment
    ///   before the casting of that spell was proposed".
    pub asks_targets: Option<Seat>,
    /// The player, if any, whose priority offers each untapped mana source's mana abilities on
    /// their own, the mana floating until spent or the step ends: a human, who taps a land
    /// before casting to choose its mana over the payment the engine would pick, as an Arena
    /// player clicks one. For everyone else tapping ahead of a payment is dominated by tapping
    /// during it (§10), so nothing is offered, and a priority whose only actions are these is
    /// still answered as a lone pass. Their payments also pick which sources to tap by looking
    /// ahead over the rest of their turn (§10), as a player would, at a cost search's
    /// rollouts don't pay.
    ///
    /// - see [CR 605.3a](https://yawgatog.com/resources/magic-rules/#R6053a): "A player may
    ///   activate an activated mana ability whenever they have priority".
    /// - see [CR 106.4](https://yawgatog.com/resources/magic-rules/#R1064): mana "can stay in the
    ///   player's mana pool as unspent mana. Each player's mana pool empties at the end of each
    ///   step and phase".
    pub taps_mana: Option<Seat>,
    /// The players who aren't offered activations that would do nothing
    /// ([`vellum_card::Ability::needs`]): everyone under the smart stops, search and rollouts included,
    /// which then spend no effort on them, and a human not in full control. Full control and
    /// the exact stops offer them, as the rules do: an activation that does nothing is still
    /// legal (see [CR 602.2](https://yawgatog.com/resources/magic-rules/#R6022)).
    pub hides_pointless: PlayerSet,
    /// The players whose attack declaration also offers one pick that declares
    /// every eligible attacker interchangeable with a candidate (`Opt::AttackAll`), where the
    /// single picks would ask nothing in between: everyone under the smart stops, search and
    /// rollouts included, so a board of many identical tokens attacks in one decision rather
    /// than one each. A human is never offered it, nor anyone under the exact stops, which
    /// offer each attacker on its own as the rules declare them (see
    /// [CR 508.1a](https://yawgatog.com/resources/magic-rules/#R5081a): "The active player
    /// chooses which creatures that they control, if any, will attack"). Every declaration
    /// stays reachable by single picks.
    pub group_picks: PlayerSet,
    /// The players who, having passed priority with a triggered ability on top of
    /// the stack, passes again without being asked while each next entry to resolve is the
    /// same trigger again: everyone under the smart stops, search and rollouts included, so
    /// thirty identical triggers ask for one priority decision rather than thirty. Anything put
    /// on the stack, or a different trigger next, asks again. A human is never given it, nor
    /// anyone under the exact stops, who receive priority before each resolution as the rules
    /// give it (see [CR 117.3b](https://yawgatog.com/resources/magic-rules/#R1173b): "The
    /// active player receives priority after a spell or ability (other than a mana ability)
    /// resolves."). A pass is always legal, so every line this produces is a legal line.
    pub passes_identical_triggers: PlayerSet,
    /// The players who, as the active player, pass their postcombat main phase without being
    /// asked when their precombat main phase was quiet ([`Turn::quiet_main`]): they passed it
    /// with the stack empty, and no player has acted and no creature has attacked since, so
    /// the postcombat main phase offers them what they already declined. Search and rollouts
    /// set it for everyone, so that passing the precombat main phase is scored as passing both
    /// main phases unless the opponent acts or there is combat. An agent in a game applies the
    /// same rule to its own decision, so no game's decisions differ from what they were. A
    /// pass is always legal (see [CR 117.3d](https://yawgatog.com/resources/magic-rules/#R1173d):
    /// "If a player has priority and chooses not to take any actions, that player passes."),
    /// so every line this produces is a legal line.
    pub passes_quiet_main: PlayerSet,
    /// The player, if any, offered activations that would do nothing without their stopping
    /// for them: a human under the smart stops, who may still tap Currency Converter with
    /// nothing exiled, as the rules allow (see [CR 602.2](https://yawgatog.com/resources/magic-rules/#R6022):
    /// "To activate an ability is to put it onto the stack and pay its costs"), but whose turn
    /// should not halt on an action no strong player would take. A priority whose only actions
    /// besides passing are these (and mana abilities on their own, [`Profile::taps_mana`]) is
    /// answered as a lone pass, as the smart stops answer one where passing is all a player can
    /// do (see [CR 117.3d](https://yawgatog.com/resources/magic-rules/#R1173d)).
    pub quiet_pointless: Option<Seat>,
    /// The seat that confirms a mana payment even if there is only one way to pay.
    pub asks_payment: Option<Seat>,
    /// The seat that orders simultaneous triggers even if they are interchangeable.
    pub asks_trigger_order: Option<Seat>,
}

/// Feeds `h` what an array of one flag for each of the first two seats fed, then the later
/// seats' flags only where they are not all the same: a profile that sets a flag for everyone,
/// or for nobody past the first two seats, hashes as it did before games seated more players.
fn hash_seat_flags<H: Hasher>(players: PlayerSet, h: &mut H) {
    [players.contains(Seat::P0), players.contains(Seat::P1)].hash(h);
    let later = Seat::ALL[2..]
        .iter()
        .filter(|&&p| players.contains(p))
        .count();
    if later != 0 && later != Seat::MAX - 2 {
        players.hash(h);
    }
}

impl Hash for Profile {
    fn hash<H: Hasher>(&self, h: &mut H) {
        let Profile {
            stops,
            custom_stops: _,
            limits,
            breakpoint,
            payment,
            full_control,
            asks_targets,
            taps_mana,
            hides_pointless,
            group_picks,
            passes_identical_triggers,
            passes_quiet_main,
            quiet_pointless,
            asks_payment,
            asks_trigger_order,
        } = self;
        stops.hash(h);
        // What an array of the first two seats' step stops fed, then a later seat's own stops
        // if it has them, so that a profile hashes as it did before games seated more players.
        [self.step_stops(Seat::P0), self.step_stops(Seat::P1)].hash(h);
        if let Some((seat, stops)) = self.custom_stops
            && seat.index() >= 2
        {
            (seat, stops).hash(h);
        }
        limits.hash(h);
        breakpoint.hash(h);
        payment.hash(h);
        full_control.hash(h);
        asks_targets.hash(h);
        taps_mana.hash(h);
        for players in [hides_pointless, group_picks, passes_identical_triggers] {
            hash_seat_flags(*players, h);
        }
        quiet_pointless.hash(h);
        // Only where someone has it, so that the positions games record hash as they did.
        if !passes_quiet_main.is_empty() {
            hash_seat_flags(*passes_quiet_main, h);
        }
        // Preserve the hashes of benchmark positions that use neither setting.
        if asks_payment.is_some() || asks_trigger_order.is_some() {
            (asks_payment, asks_trigger_order).hash(h);
        }
    }
}

impl Profile {
    /// Everything the rules offer, less what §7.2 settles silently.
    pub const EXACT: Profile = Profile {
        stops: Stops::Exact,
        custom_stops: None,
        limits: Limits::DEFAULT,
        breakpoint: None,
        payment: Payment::KeepMostPayable,
        full_control: None,
        asks_targets: None,
        taps_mana: None,
        asks_payment: None,
        asks_trigger_order: None,
        hides_pointless: PlayerSet::NOBODY,
        group_picks: PlayerSet::NOBODY,
        passes_identical_triggers: PlayerSet::NOBODY,
        passes_quiet_main: PlayerSet::NOBODY,
        quiet_pointless: None,
    };
    /// The smart stops, for search and, by default, for humans.
    pub const SMART: Profile = Profile {
        stops: Stops::Smart,
        custom_stops: None,
        limits: Limits::DEFAULT,
        breakpoint: None,
        payment: Payment::KeepMostPayable,
        full_control: None,
        asks_targets: None,
        taps_mana: None,
        asks_payment: None,
        asks_trigger_order: None,
        hides_pointless: PlayerSet::EVERYONE,
        group_picks: PlayerSet::EVERYONE,
        passes_identical_triggers: PlayerSet::EVERYONE,
        passes_quiet_main: PlayerSet::NOBODY,
        quiet_pointless: None,
    };

    /// `player`'s steps under the smart stops: their own choice ([`Profile::custom_stops`]), or
    /// [`StepStops::SMART`].
    #[inline]
    pub fn step_stops(self, player: Seat) -> StepStops {
        match self.custom_stops {
            Some((seat, stops)) if seat == player => stops,
            _ => StepStops::SMART,
        }
    }

    /// Whether `player`'s priority offers activating mana abilities on their own: under
    /// manual payment, or while [`Profile::taps_mana`] names them.
    #[inline]
    pub fn floats_for(self, player: Seat) -> bool {
        self.payment == Payment::Manual || self.taps_mana == Some(player)
    }

    /// Whether `player`'s priority now is a decision even when passing is all they can do: at
    /// the breakpoint, or under their full control.
    #[inline]
    pub fn asks_pass(self, turn: Turn, player: Seat) -> bool {
        self.breaks_at(turn) || self.full_control == Some(player)
    }

    /// Whether the open priority is the active player's first in the breakpoint's step.
    #[inline]
    pub fn breaks_at(self, turn: Turn) -> bool {
        self.breakpoint.is_some_and(|b| {
            b.turn == turn.number
                && b.step == turn.step
                && turn.priority == turn.active
                && turn.passes == 0
        })
    }
}
