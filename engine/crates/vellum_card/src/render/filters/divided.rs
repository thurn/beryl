//! The recipients a total of damage is divided among: "divided as you choose among one or two
//! targets", "any number of target creatures".

use super::Kind;
use crate::filter::Filter;
use crate::render::Ctx;
use crate::render::words::list;
use crate::target::{TargetKind, TargetSpec};

impl Ctx {
    /// The recipients after "divided as you choose among".
    pub(in crate::render) fn divided_recipients(
        &mut self,
        index: crate::SpecIx,
        total: u8,
    ) -> String {
        let Some(&spec) = self.targets.get(index.index()) else {
            return "targets".to_owned();
        };
        if let Some(mentioned) = self.mentioned.get_mut(index.index()) {
            *mentioned = true;
        }
        self.divided_recipients_spec(spec, total, true)
    }

    pub(in crate::render) fn divided_recipients_spec(
        &mut self,
        spec: TargetSpec,
        total: u8,
        with_target: bool,
    ) -> String {
        if spec.kind == TargetKind::PermanentOrPlayer {
            return match (spec.required() == 0, total) {
                (true, 1) => "up to one target",
                (false, 1) => "one target",
                (false, 2) => "one or two targets",
                _ => "any number of targets",
            }
            .to_owned();
        }
        let target_word = if with_target { "target " } else { "" };
        let kind = if spec.kind == TargetKind::Player {
            Kind::Player
        } else {
            Kind::Permanent
        };
        let noun = self.noun(spec.filter, kind);
        let other = if spec.other { "other " } else { "" };
        // A prompt for "up to that many target creatures" names the number its ability
        // carries in figures: "up to 2 creatures".
        if spec.up_to_carried && !with_target && total > 1 {
            return format!("up to {total} {other}{}", noun.plural(kind));
        }
        if total == 1 {
            let count = if spec.required() == 0 {
                "up to one"
            } else {
                "one"
            };
            return format!("{count} {other}{target_word}{}", noun.singular(kind));
        }
        let count = if spec.required() == 0 || total > 2 {
            "any number of"
        } else {
            "one or two"
        };
        let names = if let Filter::AnyOf(filters) = spec.filter {
            let alternatives: Vec<_> = filters
                .iter()
                .map(|&f| self.noun(f, kind).plural(kind))
                .collect();
            list(&alternatives, "and/or")
        } else {
            noun.plural(kind)
        };
        format!("{count} {other}{target_word}{names}")
    }
}
