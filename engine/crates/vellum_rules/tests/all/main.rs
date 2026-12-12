#![allow(
    clippy::wildcard_enum_match_arm,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::disallowed_methods
)]

//! Engine tests, driven through `next` and `apply` with test-only cards.
//!
//! The tests set games up as a caller of the facade does, with the kernel's names beside the
//! rules' own, so `facade` below is the facade plus the kernel modules it keeps to itself.
//! They live here, outside the library, so that an edit to a test recompiles only these tests
//! and not the 60,000 lines of `vellum_rules` they call.

mod abilities_away;
mod ability_removal;
mod activation_costs;
mod activation_limits;
mod activation_locks;
mod affinity;
mod alternative_cost_rule;
mod amass;
mod any_target;
mod attack_keywords;
mod banned;
mod batched_storm;
mod batched_triggers;
mod battles;
mod bestow;
mod blight;
mod blitz;
mod block_keywords;
mod block_triggers;
mod bolster;
mod cant_gain_life;
mod capabilities;
mod cascade;
mod cast;
mod cast_limit;
mod cast_triggers;
mod cast_with_objects;
mod casting;
mod choose_cards;
mod chosen;
mod class_level;
mod class_protection;
mod colors_spent;
mod combat;
mod companion;
mod conditional_alternative_cost;
mod conditional_mana;
mod conditional_player_rules;
mod convoke;
mod costly_mana;
mod countdowns;
mod counter_growth;
mod counter_mana;
mod counter_protection;
mod counter_removed;
mod counter_replacements;
mod counters_put;
mod craft;
mod crimes;
mod cycling_triggers;
mod damage_counters;
mod damage_to_player;
mod dash;
mod day_night;
mod dealt_damage;
mod delayed;
mod designations;
mod devoid;
mod devotion_condition;
mod dice;
mod dies_keywords;
mod discard;
mod disturb;
mod divided_amount;
mod divided_damage;
mod draw_limit;
mod drawn;
mod dungeons;
mod earthbend;
mod echo;
mod edicts;
mod effects;
mod emblem_statics;
mod encore;
mod entering;
mod entering_together;
mod enters_counters;
mod entry_choices;
mod escape;
mod evasion;
mod events;
mod every_creature_type;
mod face_down;
mod fight;
mod finality;
mod flashback;
mod floating_triggers;
mod free_play;
mod from_among;
mod game;
mod gift;
mod granted_upkeep;
mod grants;
mod graveyard_abilities;
mod graveyard_costs;
mod graveyard_return;
mod graveyard_triggers;
mod hand_activation;
mod hand_mana;
mod hexproof_stun;
mod hideaway;
mod identical_triggers;
mod invariants;
mod keep_by_type;
mod land_plays;
mod land_types;
mod large_numbers;
mod layer_inputs;
mod layer_sets;
mod leave_stack;
mod lent;
mod library;
mod library_actions;
mod library_top;
mod life_costs;
mod life_gain_triggers;
mod life_lost;
mod madness;
mod magecraft;
mod mana_spent;
mod mana_stacks;
mod manifest;
mod many_layers;
mod may_pay;
mod miracle;
mod mobilize;
mod modal;
mod monstrosity;
mod mulligan;
mod multiplayer;
mod named;
mod named_entering;
mod ninjutsu;
mod no_mana_cost;
mod off_battlefield_static;
mod once_each_turn;
mod opening_hand;
mod outlet_payment;
mod paid;
mod paid_entry;
mod payment;
mod phasing;
mod phyrexian;
mod player_counters;
mod poison;
mod preparation;
mod proliferate;
mod reconfigure;
mod reflexive;
mod regeneration;
mod remembered_mana;
mod repeat;
mod repeat_modes;
mod replace;
mod replay;
mod replicate;
mod resolving_mana;
mod restricted_mana;
mod retarget;
mod retrace;
mod reveal_until;
mod revolt;
mod ring;
mod rules;
mod sacrifice_costs;
mod sacrifice_mana;
mod sacrifice_triggers;
mod saddle;
mod saga;
mod search;
mod search_zones;
mod self_shuffle;
mod shadow;
mod shared_zones;
mod shield_counters;
mod shroud;
mod skip_untap;
mod soulbond;
mod special_actions;
mod speed;
mod spell_costs;
mod splice;
mod split_second;
mod stack_creation;
mod stacks;
mod stall;
mod static_abilities;
mod station;
mod stax;
mod stun_targets;
mod subgames;
mod subtype_protection;
mod surveil;
mod suspend;
mod tap_triggers;
mod tokens_roles;
mod trackers;
mod triggers;
mod turn_plan;
mod upkeep_costs;
mod ward;
mod warp;
mod widths;
mod xvalues;
mod zone_prohibitions;

mod facade {
    pub use vellum_kernel::{
        PlayerSet, bitboard, chance, decision, filter, fixed, ids, observation, state, table, zone,
    };
    pub use vellum_kernel::{
        bitboard::Bitboard,
        copiable::additions,
        decision::{
            Answers, Candidates, Choice, Decision, DecisionKind, Opt, Outcome, Replay, StallReason,
            Step,
        },
        ids::{Seat, Slot},
        layout::{Large, Layout},
        observation::Observation,
        profile::{Payment, Profile},
        rng,
        state::{State, TurnStep},
        table::{CardTable, Decklist, GameTable},
    };
    pub use vellum_rules::*;
}

use std::hash::{DefaultHasher, Hash, Hasher};

use crate::facade::card::{
    Ability, CardDef, Face, ManaColor, ManaCost, ManaSet, Subtype, Subtypes, Supertypes, Types,
};
use crate::facade::{
    CardTable, Choice, Decision, DecisionKind, Decklist, GameTable, Observation, Opt, Outcome,
    Replay, Scratch, State, Step, apply, next,
};
use vellum_kernel::format::Format;

fn fixture_slots<S: crate::facade::ids::SlotId>(
    set: crate::facade::bitboard::Bitboard<S>,
) -> impl Iterator<Item = S> {
    S::all().filter(move |&slot| set.contains(slot))
}

pub(crate) static LAND: CardDef = CardDef {
    name: "Test Land",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        supertypes: Supertypes::BASIC,
        types: Types::LAND,
        subtypes: crate::facade::card::SubtypeWords::new(Subtypes::of(&[Subtype::Plains])),
        abilities: &[Ability::tap_for_mana(ManaSet::one(ManaColor::White))],
        ..Face::EMPTY
    }],
    tokens: &[],
};

pub(crate) static DUAL: CardDef = CardDef {
    name: "Test Dual",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::LAND,
        subtypes: crate::facade::card::SubtypeWords::new(Subtypes::of(&[
            Subtype::Plains,
            Subtype::Island,
        ])),
        abilities: &[
            Ability::tap_for_mana(ManaSet::one(ManaColor::White)),
            Ability::tap_for_mana(ManaSet::one(ManaColor::Blue)),
        ],
        ..Face::EMPTY
    }],
    tokens: &[],
};

pub(crate) static LEGEND: CardDef = CardDef {
    name: "Test Legend",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        supertypes: Supertypes::LEGENDARY,
        types: Types::LAND,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// Black mana, which no test land makes.
const UNPAYABLE: ManaCost = ManaCost::new(0, [0, 0, 1, 0, 0, 0]);

/// Nonland cards no test land can pay for: they only sit in hands and libraries.
pub(crate) static SPELL_A: CardDef = CardDef {
    name: "Test Spell A",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        cost: UNPAYABLE,
        types: Types::SORCERY,
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

pub(crate) static SPELL_B: CardDef = CardDef {
    name: "Test Spell B",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        cost: UNPAYABLE,
        types: Types::INSTANT,
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

pub(crate) static CARDS: CardTable = CardTable::new(&[&LAND, &DUAL, &LEGEND, &SPELL_A, &SPELL_B]);

pub(crate) const LANDS: &Decklist = &[(40, "Test Land")];
pub(crate) const MIXED: &Decklist = &[(20, "Test Land"), (20, "Test Spell A")];

pub(crate) fn table(decks: [&Decklist; 2]) -> GameTable {
    GameTable::new(Format::CONSTRUCTED, &CARDS, decks).unwrap()
}

pub(crate) fn fingerprint(s: &State) -> u64 {
    let mut h = DefaultHasher::new();
    s.hash(&mut h);
    h.finish()
}

/// Plays the first option of every decision but priority, where it plays a land if it can:
/// the starting player plays first, and everyone keeps.
pub(crate) fn land_go(_obs: Observation<'_>, d: &Decision) -> Choice {
    match d.kind {
        DecisionKind::Priority => Choice((d.len() - 1) as u16),
        _ => Choice(0),
    }
}

/// Plays a game to the end, calling `watch` before every decision.
pub(crate) fn play(
    t: &GameTable,
    s: &mut State,
    mut agent: impl FnMut(Observation<'_>, &Decision) -> Choice,
    mut watch: impl FnMut(&State, &Decision),
) -> Outcome {
    let mut x = Scratch::new();
    loop {
        match next(s, t, &mut x, &mut Replay) {
            Step::Over(outcome) => return outcome,
            Step::Decide(d) => {
                watch(s, &d);
                let c = agent(Observation::new(s, d.player), &d);
                apply(s, t, &mut x, &mut Replay, c);
            }
        }
    }
}

/// Advances to the next decision, which must exist.
pub(crate) fn decide(t: &GameTable, s: &mut State) -> Decision {
    match next(s, t, &mut Scratch::new(), &mut Replay) {
        Step::Decide(d) => d,
        Step::Over(o) => panic!("the game ended: {o:?}"),
    }
}

/// Plays first and keeps, returning the first priority decision of the game.
pub(crate) fn begin(t: &GameTable, s: &mut State) -> Decision {
    loop {
        let d = decide(t, s);
        match d.kind {
            DecisionKind::PlayOrDraw => {
                assert_eq!(d.candidates.option(Choice(0)), Some(Opt::Play));
                apply(s, t, &mut Scratch::new(), &mut Replay, Choice(0));
            }
            DecisionKind::KeepOrMulligan => {
                apply(s, t, &mut Scratch::new(), &mut Replay, Choice(0));
            }
            _ => return d,
        }
    }
}

/// The other seat of a table of two. A test at a table of two names it this way; rules code
/// asks the state for `opponents_of` or `next_player`.
trait Other {
    fn other(self) -> crate::facade::ids::Seat;
}

impl Other for crate::facade::ids::Seat {
    fn other(self) -> crate::facade::ids::Seat {
        match self {
            crate::facade::ids::Seat::P0 => crate::facade::ids::Seat::P1,
            crate::facade::ids::Seat::P1 => crate::facade::ids::Seat::P0,
            crate::facade::ids::Seat::P2
            | crate::facade::ids::Seat::P3
            | crate::facade::ids::Seat::P4
            | crate::facade::ids::Seat::P5 => panic!("two-player only"),
        }
    }
}
