//! Walking a definition: every [`Filter`], [`Amount`], [`Condition`], [`Objects`] and [`Players`] it
//! holds, wherever it holds one, for a check that must see them all, and every
//! [`Subtype`](crate::Subtype) it names.

mod ability;
mod effect;
mod expr;

pub use ability::FilterIx;

use crate::ability::Behavior;
use crate::characteristics::Subtypes;
use crate::continuous::Modification;
use crate::counter::CounterKind;
use crate::definition::CardDef;
use crate::effect::{Amount, Condition, Effect, Objects, Players};
use crate::filter::Filter;
use crate::words::Words;

/// A part of a definition a walk meets: each filter, amount, condition, object and player
/// expression, and each counter kind an instruction or replacement places, those inside
/// another included.
#[derive(Clone, Copy, Debug)]
pub enum Node<'a> {
    Filter(&'a Filter),
    Amount(&'a Amount),
    Condition(&'a Condition),
    Objects(&'a Objects),
    Players(&'a Players),
    /// A counter kind an instruction or replacement effect places on an object or player.
    PlacedCounter(CounterKind),
}

/// What is done with each part met.
type Visit<'a> = &'a mut dyn FnMut(Node<'_>);

impl CardDef {
    /// Calls `visit` with every filter of the card's faces ([`CardDef::walk`]).
    pub fn filters(&self, visit: &mut dyn FnMut(&Filter)) {
        self.walk(&mut |node| {
            if let Node::Filter(filter) = node {
                visit(filter);
            }
        });
    }

    /// Calls `visit` with every filter, amount and condition of the card's faces: those of
    /// its abilities, of the abilities it grants and of the costs it is cast with, those
    /// inside them included. A token it makes is a card of its own ([`CardDef::tokens`]) and
    /// is not walked.
    pub fn walk(&self, visit: Visit) {
        for face in self.faces {
            for ability in face.abilities.iter().chain(face.grants) {
                ability.walk(visit);
            }
            for option in face.casting {
                if let crate::CastingOption::Alternative {
                    condition: Some(condition),
                    ..
                } = option
                {
                    condition.walk(visit);
                }
            }
            let options = face.casting.iter().flat_map(|option| option.parts());
            for part in face.additional_cost.iter().chain(options) {
                part.walk(visit);
            }
        }
    }

    /// Calls `visit` with every set of subtypes an object of the card can have or a rule of
    /// it can ask about: each face's printed subtypes, each subtype a filter names
    /// ([`Filter::SubtypeWord`]) and each a continuous effect gives
    /// ([`Modification::AddSubtypeWord`], [`Modification::SetSubtypeWord`],
    /// [`Modification::SetLandTypeWords`]), in its static abilities or its effect data. The
    /// game numbers what this finds (`vellum_kernel`'s `GameTable`); a Rust body that names
    /// another subtype is read by nothing, so it names none a game does not.
    ///
    /// These are the words as printed ([`Words::NONE`]). A subtype that a text change makes
    /// a word read as is named by the card that changes the text: an effect that replaces
    /// one basic land type with another ([`Effect::ChangeText`]) names all five.
    pub fn subtypes(&self, visit: &mut dyn FnMut(Subtypes)) {
        let printed = &Words::NONE;
        for face in self.faces {
            visit(face.subtypes.read(printed).union(face.keywords.landwalk()));
        }
        self.given_subtypes(visit);
        let mut named = Subtypes::NONE;
        self.filters(&mut |filter| {
            if let Filter::SubtypeWord(word) = *filter {
                named = named.with(word.read(printed));
            }
        });
        visit(named);
    }

    /// Calls `visit` with every set of subtypes the card can give an object other than by a
    /// face's printed type line: a copy exception's added subtype, and each subtype a
    /// continuous effect of its static abilities, its grants or its effect data gives. These
    /// are [`CardDef::subtypes`] less the printed type lines and the subtypes only asked
    /// about, so an object whose face does not print a subtype that no card of its game gives
    /// this way never has it, whatever effects apply to it.
    pub fn given_subtypes(&self, visit: &mut dyn FnMut(Subtypes)) {
        for face in self.faces {
            // A copy exception's "is an Illusion in addition to its other types" (CR 707.9b).
            for change in face.excepts.iter().flat_map(|exception| exception.0) {
                if let crate::CopyChange::AddSubtype(subtype) = *change {
                    visit(Subtypes::of(&[subtype]));
                }
            }
            for ability in face.abilities.iter().chain(face.grants) {
                if let Some(spec) = ability.layer() {
                    for given in spec
                        .modifications
                        .iter()
                        .filter_map(Modification::granted_subtypes)
                    {
                        visit(given);
                    }
                }
                if let Behavior::Data(effect) = ability.body() {
                    visit(effect.subtypes());
                }
            }
        }
    }

    /// Calls `visit` with every token and emblem the effect data of the card's faces
    /// creates ([`Effect::CreateTokens`], [`Effect::CreateTappedTokens`],
    /// [`Effect::CreateAttackingTokens`],
    /// [`Effect::Amass`], [`Effect::GetEmblem`], the Ring's emblems of an [`Effect::RingTempts`]
    /// ([`crate::designations::RING_LEVELS`]), and the token of an [`Effect::Keyword`], such
    /// as fabricate's Servo): what the card must list among what it creates ([`CardDef::tokens`])
    /// for a game to have them.
    pub fn creates(&self, visit: &mut dyn FnMut(&'static CardDef)) {
        self.made(false, visit);
    }

    /// Calls `visit` with every emblem the effect data of the card's faces gives a player
    /// ([`Effect::GetEmblem`]): of what [`CardDef::creates`] visits, those whose abilities
    /// work in the command zone (see CR 114.4).
    pub fn emblems(&self, visit: &mut dyn FnMut(&'static CardDef)) {
        self.made(true, visit);
    }

    /// [`CardDef::creates`], or with `emblems_only` [`CardDef::emblems`].
    fn made(&self, emblems_only: bool, visit: &mut dyn FnMut(&'static CardDef)) {
        let visit = std::cell::RefCell::new(visit);
        for face in self.faces {
            // A modal spell's modes hold their own effects, which may create too.
            let effects = face.abilities.iter().chain(face.grants);
            for effect in effects.flat_map(crate::Ability::data_effects) {
                effect.any(&|instruction| {
                    if let Effect::GetEmblem { emblem: made, .. } = *instruction {
                        (visit.borrow_mut())(made);
                    } else if let Effect::RingTempts(_) = *instruction {
                        // The Ring's emblem, at each level it can reach (see CR 701.54c).
                        for made in &crate::designations::RING_LEVELS {
                            (visit.borrow_mut())(made);
                        }
                    } else if !emblems_only
                        && let Effect::CreateTokens { token: made, .. }
                        | Effect::CreateTappedTokens { token: made, .. }
                        | Effect::CreateAttackingTokens { token: made, .. }
                        | Effect::Amass {
                            army: crate::Army { token: made, .. },
                            ..
                        } = *instruction
                    {
                        (visit.borrow_mut())(made);
                    } else if !emblems_only
                        && let Effect::Keyword(keyword) = *instruction
                        && let Some(made) = keyword.token()
                    {
                        (visit.borrow_mut())(made);
                    }
                    false
                });
            }
        }
    }

    /// Calls `visit` with each designation the effect data of the card's faces gives a
    /// player ([`Effect::TakeDesignation`]): the card must list the designation's definition
    /// among what it creates ([`CardDef::tokens`]) for a game to have its abilities.
    pub fn gives(&self, visit: &mut dyn FnMut(crate::PlayerDesignation)) {
        let visit = std::cell::RefCell::new(visit);
        for face in self.faces {
            let effects = face.abilities.iter().chain(face.grants);
            for effect in effects.flat_map(crate::Ability::data_effects) {
                effect.any(&|instruction| {
                    if let Effect::TakeDesignation { designation, .. } = *instruction {
                        (visit.borrow_mut())(designation);
                    }
                    false
                });
            }
        }
    }
}

#[cfg(test)]
mod tests;
