//! Wording for a condition that an object is of a kind or has a status: "if it's a land
//! card", "if this creature isn't saddled".

use super::super::filters::Kind;
use super::super::words::{be, was};
use super::{Ctx, kind_of};
use crate::effect::Objects;
use crate::filter::Filter;
use crate::target::TargetKind;

impl Ctx {
    /// "If that artifact is an Equipment", "if it's a land card": a permanent target said
    /// before is "that [kind]", and a card is "it".
    pub(super) fn is_condition(&mut self, objects: Objects, filter: Filter) -> String {
        // "If this creature isn't saddled": a status said by its adjective alone. Oracle says
        // "is untapped" rather than "isn't tapped".
        if let Filter::Not(inner) = filter
            && *inner != Filter::Tapped
            && let Some(adjective) = self.noun(*inner, Kind::Permanent).adjectives_only()
        {
            return format!("{} isn't {adjective}", self.objects(objects));
        }
        let permanent = match objects {
            Objects::Target(n) => self
                .targets
                .get(n.index())
                .copied()
                .filter(|spec| spec.kind == TargetKind::Permanent),
            Objects::This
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
        };
        let (what, kind) = match permanent {
            Some(spec) => {
                let head = self.noun(kind_of(spec.filter), Kind::Permanent);
                (
                    format!("that {}", head.singular(Kind::Permanent)),
                    Kind::Permanent,
                )
            }
            None => (self.objects(objects), Kind::Card(None)),
        };
        let noun = self.noun(filter, kind);
        let noun = noun
            .adjectives_only()
            .unwrap_or_else(|| noun.indefinite(kind));
        // "If it was a permanent card": the card the instruction before moved is no longer
        // where it was, so its condition is said in the past.
        let moved =
            objects == Objects::Those && permanent.is_none() && self.done_this_way.is_some();
        let verb = if moved {
            was(&what, self.is_plural(objects))
        } else {
            be(&what, self.is_plural(objects), true)
        };
        format!("{verb} {noun}")
    }
}
