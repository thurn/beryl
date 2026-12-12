//! The facade other crates import: Vellum's rules (`vellum_rules`) and the game state they run
//! on (`vellum_kernel`), each under the path it had when the engine was one crate.
//! `docs/engine-architecture.md` is the design.
//!
//! The engine is a state machine that never calls the AI: [`next`] advances a [`State`] until
//! a player must decide or the game ends, and [`apply`] consumes one [`Choice`]. It is generic
//! over the state's storage [`Layout`]; in [`Small`], the one search runs on, the state is one
//! flat `Copy` value. The cards live in shared read-only tables ([`CardTable`],
//! [`GameTable`]). Players see the game only through an [`Observation`].
//!
//! Nothing is defined here. A caller stays on this crate until it moves to the two behind it
//!.

// The game state and everything that writes it are the kernel's.
pub use vellum_kernel::DayNight;
pub use vellum_kernel::copiable::additions;
pub use vellum_kernel::format::{Format, ZoneRule};
pub use vellum_kernel::repeats::{SAME_STATE_LIMIT, SameState};
pub use vellum_kernel::{
    bitboard, chance, chosen, decision, definition, filter, fixed, ids, observation, query,
    relayout, repeats, rng, stacks, state, static_ability, table, zone,
};
// The rules' modules, among them `layout` and `profile`: the kernel's layouts and restriction
// profiles, with the rules' stops beside the profiles. A card file with a Rust body takes the
// rules library, `CustomBody` and `custom_body` from `vellum_rules` itself.
pub use vellum_rules::keywords::echo::came_under_control as echo_came_under_control;
pub use vellum_rules::replacement::entering_cost;
pub use vellum_rules::replacement::event;
pub use vellum_rules::{card, coverage, engine, layout, profile};

pub use bitboard::Bitboard;
pub use decision::{
    Answers, Candidates, Choice, Decision, DecisionKind, OPTIONS, Opt, Outcome, Refusal, Replay,
    StallReason, Step,
};
pub use ids::{CardId, CardIx, LargeCardIx, LargeSlot, Seat, Slot, SlotId, SlotPlace};
pub use layout::{Large, Layout, LifeNumber, Number, SignedNumber, Small, UnsignedNumber};
pub use observation::Observation;
pub use profile::{
    Breakpoint, Limits, NextStop, Payment, Profile, StepStops, Stops, can_declare_blockers,
    next_step_stop, next_stop,
};
pub use relayout::Relayout;
pub use state::{State, TurnStep, Zone, ZoneKey};
pub use table::{CardTable, Decklist, GameTable, TableError};
pub use vellum_kernel::invariants::{At, Violation};
pub use vellum_kernel::{CombatPosition, Placement, StepPosition, StepTarget, TurnPhase};
pub use vellum_kernel::{Misfit, PlayerSet};
pub use vellum_rules::{
    AdvanceUntil, Counts, CustomBody, Game, Resolution, Scratch, activation_mana, apply,
    apply_decided, attack_refusal, cast_payable, castable_from_graveyard, check_references,
    chosen_cost_being_paid, concede, converge_x, cost_being_cast, cost_in_hand, custom_body,
    flashback_paid, interchangeable, land_plays_left, mana_before_parts, mana_contribution,
    miracle_payable, next, next_in_step, next_within, observe, paused_events, payable_responses,
    phyrexian_least_life, pointless, preferred_damage, protected_from_everything, rederive,
    refusal, saga_chapters, target_takes, view, wins_instead_of_drawing,
};
