//! Rendering a definition back to Oracle-style rules text, which is compared with
//! Scryfall's Oracle text. A cheap model's typical
//! error is a plausible definition that differs from the card, and the rendered text makes
//! that error mechanical to find. The same templates give the UI the rules text of an
//! ability ([`render_ability`]).
//!
//! Every vocabulary entry has its English template here, written as an exhaustive `match`,
//! so an entry added without one does not compile. The wording follows the rules each entry
//! cites and Oracle's modern templating: an object refers to itself as "this creature" or
//! "this spell", and a legendary one by the first part of its name
//! ([CR 201.5](https://yawgatog.com/resources/magic-rules/#R2015): "Text that refers to the
//! object it's on by name means just that particular object").
//!
//! This module is for tools and the UI only. It allocates `String`s, and nothing the engine
//! runs while it plays, rollouts above all, calls it.
//!
//! - [`words`]: numbers, articles, lists, mana symbols, characteristics.
//! - [`filters`]: what a [`crate::Filter`] or [`crate::TargetSpec`] says as a noun phrase.
//! - [`references`]: objects, players, amounts and conditions.
//! - [`effects`]: one template per [`crate::Effect`] instruction, each kind of instruction
//!   in a file of its own ([`moves`], [`zones`], [`resources`], [`permissions`],
//!   [`copies`], [`modify`], [`prevention`], [`phases`]).
//! - [`costs`] and [`triggers`]: an activated ability's cost and a triggered ability's
//!   trigger.
//! - [`abilities`]: static abilities, replacements and whole abilities.
//! - [`card`]: a face's paragraphs, in Oracle's order.

mod abilities;
mod attack_keywords;
mod auras;
mod block_keywords;
mod card;
mod chosen_put;
mod clauses;
mod conditions;
mod copies;
mod costs;
mod counter_triggers;
pub use costs::{counter_payment, render_cost, render_cost_permanents};
mod designations;
mod devotion;
mod dice;
mod each_player;
mod effects;
mod filters;
mod hands;
mod joins;
mod keyword_effects;
mod mobilize;
mod modify;
mod moves;
mod opening;
mod paid;
mod permissions;
pub use permissions::opponents_exiled_counter_card;
mod phases;
mod player_rules;
mod prevention;
mod references;
mod replacements;
mod resources;
mod revealed;
mod rules;
mod statics;
mod triggers;
pub(crate) mod words;
mod zones;

#[cfg(test)]
mod tests;

pub use card::{
    render, render_ability, render_ability_of, render_ability_of_read, render_ability_read,
    render_activation_of, render_cast_choice, render_casting_option, render_chosen_modes,
    render_face, render_face_read, render_mode,
};
pub use filters::{
    render_card_filter, render_card_filter_with_x, render_divided_recipients,
    render_optional_target_subject, render_target_subject,
};
pub use mobilize::mobilize_trigger_label;
pub use words::{mana_text, mana_text_in_pair_order};

use crate::ability::AbilityKind;
use crate::characteristics::{Subtype, Supertypes, Types};
use crate::definition::Face;
use crate::effect::Players;
use crate::target::TargetSpec;
use crate::trigger::Trigger;
use crate::words::Words;

struct EachObject {
    /// Whether a card is in the ability controller's own zone.
    yours: bool,
    /// How the effect refers to this object.
    reference: &'static str,
}

/// What a rendering knows as it writes one ability: whose ability it is, its targets and
/// what the text before has already said, so that a target is "target creature" the first
/// time and "it" after, and a player's things are "their" things in a sentence about them.
#[allow(clippy::struct_excessive_bools)] // Each is one fact about the text written so far.
struct Ctx {
    /// The face the ability is on, for what the ability names by its place on the face: a
    /// delayed ability ([`crate::Effect::Delay`]) or a granted one
    /// ([`crate::Modification::Grant`]). `None` renders those as marked placeholders.
    face: Option<&'static Face>,
    /// How the object refers to itself: "this creature", "Adeline", "Time Spiral".
    this: String,
    /// Whether the object is an Aura or an Equipment, for what it is attached to.
    attached: Attached,
    /// The ability's targets, each instance of the word "target"
    /// ([CR 115.1](https://yawgatog.com/resources/magic-rules/#R1151)).
    targets: &'static [TargetSpec],
    /// Which targets the text has named, so the next mention is "it".
    mentioned: Vec<bool>,
    /// The ability's trigger, for "that card" or "that spell" ([`crate::Objects::TriggeredOn`]).
    trigger: Option<&'static Trigger>,
    /// The player the clause being written is about: their library is "their library".
    subject: Option<Players>,
    /// A "may" waiting for the next clause ([`crate::Effect::May`]).
    may: bool,
    /// Whether the next clause goes on from the one before after ", then", so a subject
    /// other than you is not said again: "each player shuffles ..., then draws seven
    /// cards".
    continued: bool,
    /// The players an [`crate::Effect::ForEachPlayer`] names, when its clauses say them as
    /// their subject: "each player shuffles", not "that player shuffles".
    group: Option<Players>,
    /// Whether the instruction before acted on several objects, so "those" is "them".
    plural: bool,
    /// Whether the cards the instruction before chose ([`crate::Effect::ChooseCards`]) are in
    /// the ability controller's own hand, library or graveyard.
    those_yours: bool,
    /// The object named by "for each", while rendering the effect on that object.
    each: Option<EachObject>,
    /// Whether the object is "it" in the text being written: in the condition of its own
    /// trigger, "when this creature dies, if it isn't a token".
    this_is_it: bool,
    /// Whether the instruction that set "those" discarded them, and whether that was several
    /// cards.
    discarded: Option<bool>,
    /// Set from `discarded` once the text names this object after the discard, so "it" would
    /// mean this object: "those" is then "the discarded card".
    those_named: Option<bool>,
    /// Whether the text just named the one card revealed from the top of a library, so "those"
    /// is "that card": "You lose life equal to that card's mana value."
    revealed_card: bool,
    carried_tokens_plural: Option<bool>,
    /// What the text calls the card one player picked from a hand and put onto the battlefield
    /// ([`Ctx::hidden_put`]), when a later instruction refers to it: "that creature" in "That
    /// creature gains haste. Sacrifice that creature at the beginning of the next end step."
    put_from_hand: Option<String>,
    /// What the instruction before did to the cards it acted on, when a condition after it
    /// may say "[a card] was [done] this way" of them: "milled".
    done_this_way: Option<&'static str>,
    /// What "that many" says after an instruction that paid a number its player chose
    /// ([`crate::Effect::MayPayAnyCounters`]): "the amount of {E} paid this way".
    paid_this_way: Option<String>,
    /// What the instruction before exiled every object of a kind, for an amount that counts
    /// them ([`Amount::ThatMany`]): "the number of creatures exiled this way".
    exiled_this_way: Option<String>,
    /// Whether a clause of the ability so far had a player other than "you" as its subject,
    /// so that the outcome of a condition about something else says "you": "target player
    /// mills a card. If a card with the chosen name was milled this way, you draw two cards."
    other_subject: bool,
    /// Whether the clauses being written say "you" as their subject ([`Ctx::clause`]).
    state_you: bool,
    /// Whether the ability being written works only in a graveyard, so that "this card" is
    /// in its owner's graveyard.
    in_graveyard: bool,
    /// The text changes the color words and subtypes are read through
    /// ([`crate::words`]). A rendering of a definition reads its printed text.
    words: Words,
    /// The announced value of X, where a prompt names a filter as it reads once X is known
    /// ("mana value 3 or less" for X = 3). Unset, X is written as the letter.
    x: Option<u8>,
    /// Whether the ability being written said "mana value X or less" for the power of its
    /// object ([`crate::Filter::ManaValueAtMostPower`]), so that its paragraph ends
    /// ", where X is this creature's power" ([`Ctx::paragraph`]).
    power_is_x: bool,
    /// The ability being written, so that a copy exception giving that same ability says
    /// "it has this ability" ([`crate::CopyChange::Has`]).
    ability: Option<crate::Ability>,
    /// Of a meld card, the names of the other card of its pair and of the combined back face
    /// they meld into ([`crate::definition::Shape::Meld`]).
    meld: Option<(&'static str, &'static str)>,
    /// The name of the face, for a trigger that names it: "transforms into Moonrage Brute".
    name: String,
}

/// What "enchanted" or "equipped" names.
#[derive(Clone, Copy)]
enum Attached {
    /// An Aura: "enchanted creature", "enchanted artifact", or "enchanted permanent" when it
    /// may enchant more than one card type
    /// ([CR 303.4b](https://yawgatog.com/resources/magic-rules/#R3034b)). `noun` is the card
    /// type its enchant ability names, or "permanent".
    Aura {
        noun: &'static str,
        /// It enchants a card in a graveyard: "enchanted creature card", where an instruction
        /// moves that card.
        card: bool,
    },
    /// An Equipment: "equipped creature"
    /// ([CR 301.5a](https://yawgatog.com/resources/magic-rules/#R3015a)).
    Equipment,
    Neither,
}

impl Ctx {
    /// A rendering of an ability of `face`, named `name`.
    fn of_face(face: &'static Face, name: &str) -> Ctx {
        let this = self_reference(face, name);
        let subtypes = face.subtypes.read(&Words::NONE);
        // A card with bestow speaks of what it enchants as its bestowed Aura does.
        let bestow = face.has_bestow();
        let attached = if subtypes.contains(Subtype::Aura) || bestow {
            let enchant = if bestow {
                crate::BESTOW_ENCHANT.targets().first()
            } else {
                face.enchant_spec()
            };
            let noun = match enchant.map(|spec| spec.filter) {
                Some(crate::Filter::Types(types)) if types == Types::CREATURE => "creature",
                Some(crate::Filter::Types(types)) if types == Types::LAND => "land",
                Some(crate::Filter::Types(types)) if types == Types::ARTIFACT => "artifact",
                Some(crate::Filter::Types(types)) if types == Types::ENCHANTMENT => "enchantment",
                Some(crate::Filter::Types(types)) if types == Types::PLANESWALKER => "planeswalker",
                _ => "permanent",
            };
            let card = enchant.is_some_and(|spec| spec.kind == crate::TargetKind::GraveyardCard);
            Attached::Aura { noun, card }
        } else if subtypes.contains(Subtype::Equipment) {
            Attached::Equipment
        } else {
            Attached::Neither
        };
        Ctx {
            face: Some(face),
            name: name.to_owned(),
            this,
            attached,
            ..Ctx::bare(AbilityKind::Static)
        }
    }

    /// A rendering of an ability with no face to read: it refers to itself as "this spell"
    /// or "this permanent".
    fn bare(kind: AbilityKind) -> Ctx {
        Ctx {
            face: None,
            this: match kind {
                AbilityKind::Spell => "this spell".to_owned(),
                AbilityKind::Activated
                | AbilityKind::Mana
                | AbilityKind::Triggered
                | AbilityKind::Static
                | AbilityKind::Replacement
                | AbilityKind::ManaChange => "this permanent".to_owned(),
            },
            attached: Attached::Neither,
            targets: &[],
            mentioned: Vec::new(),
            trigger: None,
            subject: None,
            may: false,
            continued: false,
            group: None,
            plural: false,
            those_yours: false,
            each: None,
            this_is_it: false,
            discarded: None,
            those_named: None,
            revealed_card: false,
            carried_tokens_plural: None,
            put_from_hand: None,
            done_this_way: None,
            paid_this_way: None,
            exiled_this_way: None,
            other_subject: false,
            state_you: false,
            in_graveyard: false,
            words: Words::NONE,
            x: None,
            power_is_x: false,
            ability: None,
            meld: None,
            name: String::new(),
        }
    }

    /// The same object, starting a new ability with these targets and this trigger.
    fn begin(&mut self, targets: &'static [TargetSpec], trigger: Option<&'static Trigger>) {
        self.targets = targets;
        self.mentioned = vec![false; targets.len()];
        self.trigger = trigger;
        self.subject = None;
        self.may = false;
        self.continued = false;
        self.group = None;
        self.plural = false;
        self.those_yours = false;
        self.each = None;
        self.this_is_it = false;
        self.discarded = None;
        self.those_named = None;
        self.revealed_card = false;
        self.done_this_way = None;
        self.paid_this_way = None;
        self.exiled_this_way = None;
        self.other_subject = false;
        self.state_you = false;
    }
}

/// How an object refers to itself (CR 201.5): an instant or sorcery and a legendary object
/// by name, the latter by the part before its comma ("Adeline") or a planeswalker's
/// subtype when it is their first name. Other permanents use "this" and a subtype such as
/// Saga or Siege, their card type, or "this permanent" when they have several types.
fn self_reference(face: &Face, name: &str) -> String {
    if face.is_instant_or_sorcery() {
        return name.to_owned();
    }
    if face.supertypes.contains(Supertypes::LEGENDARY) {
        let name = name.split(',').next().unwrap_or(name);
        if face.types.contains(Types::PLANESWALKER)
            && let Some((first, _)) = name.split_once(' ')
            && face
                .subtypes
                .read(&Words::NONE)
                .iter()
                .any(|subtype| subtype.name() == first)
        {
            return first.to_owned();
        }
        return name.to_owned();
    }
    for (subtype, noun) in [
        (Subtype::Aura, "Aura"),
        (Subtype::Equipment, "Equipment"),
        (Subtype::Vehicle, "Vehicle"),
        (Subtype::Spacecraft, "Spacecraft"),
        (Subtype::Planet, "Planet"),
        (Subtype::Case, "Case"),
        (Subtype::Saga, "Saga"),
        (Subtype::Siege, "Siege"),
    ] {
        if face.subtypes.read(&Words::NONE).contains(subtype) {
            return format!("this {noun}");
        }
    }
    let permanent = face.types.minus(Types::KINDRED);
    if permanent.contains(Types::CREATURE) && !permanent.contains(Types::ENCHANTMENT) {
        return "this creature".to_owned();
    }
    match words::types(permanent).as_slice() {
        [only] => format!("this {only}"),
        _ => "this permanent".to_owned(),
    }
}
