// Every reader must classify new vocabulary variants, and conversions must preserve the
// represented value. Cargo makes this crate inherit the workspace lint table as a unit.
#![deny(
    clippy::wildcard_enum_match_arm,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss
)]

//! Vellum's card vocabulary: the types a card definition is written in.
//!
//! A card is a [`CardDef`] of [`Face`]s, each with its printed characteristics and its
//! [`Ability`]s. What an ability does is its [`Behavior`]: [`Effect`] data, which the engine's
//! interpreter runs and which tools read, or a [`Custom`] Rust function for what the
//! vocabulary cannot say yet. Everything here is `'static` data built in `const` context, so
//! a definition is a `static` with no startup cost.
//!
//! A question a card or the rules ask a player is a [`Prompt`]: a [`Purpose`] from a closed
//! list, answered in that purpose's [`Shape`] ([`prompt`]).
//!
//! This crate knows nothing of the game state. It depends on no other crate, and
//! holds the identifiers definitions share with the state ([`ids`]); the kernel crate depends
//! on this one.
//!
//! Each entry cites the Comprehensive Rules it says, at
//! <https://yawgatog.com/resources/magic-rules/>.

pub mod ability;
pub mod characteristics;
pub mod check;
pub mod combo;
pub mod continuous;
pub mod cost;
pub mod counter;
pub mod decision;
pub mod definition;
pub mod designations;
pub mod effect;
mod facts;
pub mod filter;
pub mod ids;
pub mod index;
pub mod mana;
pub mod mana_notation;
pub mod phrases;
pub mod player_designation;
pub mod prompt;
pub mod render;
pub mod target;
pub mod trigger;
mod walk;
pub mod words;

pub use ability::{
    Ability, AbilityKind, Behavior, CommanderKeyword, Custom, DeckCondition, Designation,
    EARTHBEND_BECOMES, EARTHBEND_RETURN, EMBALMED, ETERNALIZED, ExtraModes, GraveyardCopy, Limit,
    MADNESS_CAST, Modal, Mode, ModePicks, OpeningHand, SUSPEND_CAST, SUSPEND_MOST, SUSPEND_UPKEEP,
    Says, Timing,
};
pub use characteristics::{
    BasicLandTypes, Colors, DistinctTypes, Keywords, Subtype, Subtypes, Supertypes, Types,
};
pub use check::Malformed;
pub use combo::{ComboAnswer, ComboDef, ComboOutcome, ComboPick, ComboStep};
pub use continuous::{
    AFFINITY_FOR_ARTIFACTS, AbilityCost, AbilitySources, Added, ChosenKind, Draws, Duration,
    GOADED, Governed, Layer, LayerSpec, Lends, Lent, LentFrom, MODIFY_PARTS, ManaChange,
    Modification, Named, PlayerRules, Protection, Replaced, Replacement, Rewrite, RuleChange,
    SourceClass, SpellCost, Tapped, When,
};
pub use cost::{
    CastingKind, CastingKinds, CastingOption, Castings, Chosen, Cost, CostAction, CostPart,
    ESCAPE_EXILES, Measure, OptionKind, OptionTrigger,
};
pub use counter::CounterKind;
pub use decision::DecisionKind;
pub use definition::{
    BESTOW_ENCHANT, CardDef, FACE_DOWN, FACE_DOWN_COPY, FACE_DOWN_WARD, FACE_DOWN_WARD_CARD,
    FACE_DOWN_WARD_COPY, Face, FaceAbility, FaceIx, FlavorWord, ObjectAbility, card,
    card_with_shape,
};
pub use effect::{
    Amount, Attacking, CastFace, CastTerms, Comparison, Condition, CopyChange, CopyException,
    DieResult, Drawers, Effect, ExileMatch, FaceDownWay, Found, KeywordEffect, LibraryOrder,
    LibraryPosition, LibraryRest, Manifest, Objects, PermitStatus, Players, PreventSide,
    Prevention, PutOnto, Recipients, Regeneration, Roll, SizedTokens, StackEffect, Stop, Taken,
    TargetChange, TimeOfDay,
};
pub use filter::Filter;
pub use ids::{Seat, TurnPhase, TurnStep, Zone, ZoneSet};
pub use index::{AbilityIx, CastingIx, ExceptIx, GrantIx, ModeIx, SpecIx};
pub use mana::{
    Hybrid, INTRINSIC_MANA, Kinds, ManaColor, ManaCost, ManaRestriction, ManaSet, Term, mana,
};
pub use phrases::{Army, not_creature_below_devotion};
pub use player_designation::PlayerDesignation;
pub use prompt::{Part, Place, Prompt, Purpose, Shape};
pub use target::{Abilities, Takes, TargetKind, TargetSpec};
pub use trigger::{
    CastNumber, CombatDamageRecipient, DamageTaker, Room, Subject, Trigger, TriggerEvent,
};
pub use walk::{FilterIx, Node};
pub use words::{
    ColorChanges, ColorWords, LandChanges, LandTypeWords, SubtypeWord, SubtypeWords, TextChange,
    TextWord, TextWords, Words,
};

/// Everything a card file uses: the vocabulary's types and its builders,
/// `use vellum_card::prelude::*;`.
pub mod prelude {
    pub use crate::backup;
    pub use crate::effect::build::*;
    pub use crate::effect::{row, row_up};
    pub use crate::phrases::cant_gain_life;
    pub use crate::phrases::{
        amass, bolster, clash_with_an_opponent, connives, connives_n, creature_you_control,
        earthbend_target, enters_tapped_with_counters, instant_or_sorcery, learn, nonbasic_land,
        not_creature_below_devotion, partner_with_search, partner_with_trigger, populate,
        tap_and_sacrifice, unless_its_controller_pays, when_enters, when_leaves, whenever_attacks,
    };
    pub use crate::{
        AFFINITY_FOR_ARTIFACTS, Ability, AbilityCost, AbilitySources, Added, Amount, Army,
        Attacking, BasicLandTypes, CardDef, CastFace, CastNumber, CastTerms, CastingKind,
        CastingOption, Castings, Chosen, ChosenKind, Colors, ComboAnswer, ComboDef, ComboOutcome,
        ComboPick, ComboStep, CommanderKeyword, Comparison, Condition, CopyChange, CopyException,
        Cost, CostAction, CostPart, CounterKind, DeckCondition, DieResult, Duration, EMBALMED,
        ETERNALIZED, Effect, ExceptIx, ExileMatch, ExtraModes, Face, FaceIx, Filter, FlavorWord,
        Found, Governed, GrantIx, KeywordEffect, Keywords, Kinds, LayerSpec, Lends, Lent, LentFrom,
        LibraryOrder, LibraryPosition, LibraryRest, ManaChange, ManaColor, ManaCost,
        ManaRestriction, ManaSet, Measure, Modal, Mode, Modification, Named, Objects, OpeningHand,
        OptionKind, Place, PlayerDesignation, PlayerRules, Players, PreventSide, Prevention,
        Prompt, Protection, Purpose, PutOnto, Recipients, Replacement, Rewrite, Room, RuleChange,
        SUSPEND_CAST, SUSPEND_UPKEEP, SizedTokens, SourceClass, SpellCost, StackEffect, Stop,
        Subtype, Subtypes, Supertypes, Taken, Tapped, TargetChange, TargetKind, TargetSpec, Term,
        TextWord, TextWords, TimeOfDay, Trigger, TriggerEvent, TurnPhase, TurnStep, Types, When,
        Zone, ZoneSet, card, card_with_shape, mana,
    };
}
