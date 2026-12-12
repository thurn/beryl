//! Which graveyards a static ability's count can read.
//!
//! Implements: none. Classifies the object sets supported by the layer evaluator.

use vellum_card::{Filter, Objects, Players, Zone};

/// The graveyards a static ability can count cards or card types in.
#[derive(Clone, Copy)]
pub enum GraveyardScope {
    All,
    Controller,
}

impl GraveyardScope {
    /// Whether the amount names all graveyards or the ability's controller's graveyard.
    pub fn of(objects: &Objects) -> Option<Self> {
        match objects {
            Objects::All {
                zone: Zone::Graveyard,
                filter: Filter::Any,
            } => Some(Self::All),
            Objects::InZoneOf {
                zone: Zone::Graveyard,
                players: Players::You,
                filter: Filter::Any,
            } => Some(Self::Controller),
            Objects::This
            | Objects::Target(_)
            | Objects::AttachedTo
            | Objects::Those
            | Objects::Each
            | Objects::LastOfThose
            | Objects::TriggeredOn
            | Objects::TriggeredOnIn(_)
            | Objects::ExiledWithThis
            | Objects::Pair
            | Objects::LibraryTop { .. }
            | Objects::Matching(..)
            | Objects::ExceptThose(_)
            | Objects::PutOntoBattlefieldWithThis
            | Objects::Convoked
            | Objects::DrawnThisTurn(_)
            | Objects::Carried
            | Objects::CarriedYouControl
            | Objects::All { .. }
            | Objects::InZoneOf { .. }
            | Objects::CardsIn { .. }
            | Objects::Everywhere(_)
            | Objects::Paid(_)
            | Objects::Other(_) => None,
        }
    }
}
