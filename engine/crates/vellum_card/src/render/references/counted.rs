//! The noun of one object a count counts: "creature you control" in "for each creature you
//! control".

use super::super::Ctx;
use super::super::filters::{Kind, zone_name};
use crate::effect::Objects;

impl Ctx {
    /// One of the objects counted, without its article: "creature you control".
    pub(in crate::render) fn one_of_counted(&mut self, objects: Objects) -> String {
        match objects {
            Objects::All { zone, filter } => {
                let kind = Kind::of_zone(zone);
                self.noun(filter, kind).singular(kind)
            }
            Objects::InZoneOf {
                zone,
                players,
                filter,
            } => {
                let owner = self.possessive(*players);
                let noun = self.noun(filter, Kind::Card(None));
                format!(
                    "{} in {owner} {}",
                    noun.singular(Kind::Card(None)),
                    zone_name(zone)
                )
            }
            Objects::DrawnThisTurn(&players) => {
                format!("card in {} hand drawn this turn", self.possessive(players))
            }
            // "For each instant and sorcery card exiled with it": the count follows the
            // sentence that names this object, so it is "it".
            Objects::Matching(&Objects::ExiledWithThis, filter) => {
                let card = Kind::Card(None);
                format!("{} exiled with it", self.noun(filter, card).singular(card))
            }
            other @ (Objects::This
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
            | Objects::Carried
            | Objects::CarriedYouControl
            | Objects::CardsIn { .. }
            | Objects::Everywhere(_)
            | Objects::Paid(_)
            | Objects::Other(_)) => self.objects(other),
        }
    }
}
