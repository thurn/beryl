//! What a [`TargetSpec`] says: "target creature", "up to one other target nonland
//! permanent", or the bare noun after "Enchant".

use super::super::Ctx;
use super::{Filter, Kind, TargetKind, TargetSpec, Zone, in_stack, list};

impl Ctx {
    /// What one instance of the word "target" says, such as "target creature", "up to one
    /// other target nonland permanent" or "two target players"
    /// ([CR 115.1](https://yawgatog.com/resources/magic-rules/#R1151)).
    pub(in crate::render) fn target_phrase(&mut self, spec: TargetSpec) -> String {
        let (kind, prefix) = match spec.kind {
            // "Target player or planeswalker": a player, or a permanent the filter accepts.
            TargetKind::PermanentOrPlayer
                if spec.filter == Filter::Types(crate::Types::PLANESWALKER) =>
            {
                (Kind::Permanent, "player or ")
            }
            TargetKind::Permanent | TargetKind::PermanentOrPlayer => (Kind::Permanent, ""),
            TargetKind::Spell | TargetKind::SpellOrAbility => (Kind::Spell, ""),
            TargetKind::SpellOrPermanent => (Kind::Permanent, "spell or "),
            TargetKind::SpellOrTriggeredAbility => (Kind::Spell, "triggered ability or "),
            TargetKind::GraveyardCard => (Kind::Card(Some(Zone::Graveyard)), ""),
            TargetKind::Player => (Kind::Player, ""),
            TargetKind::Ability | TargetKind::ActivatedAbility | TargetKind::TriggeredAbility => (
                Kind::Ability(spec.kind.abilities().expect("an ability")),
                "",
            ),
        };
        if spec == TargetSpec::any_target() {
            return "any target".to_owned();
        }
        // "Any other target" (Screaming Nemesis): any target but the ability's source.
        if spec == TargetSpec::any_target().other() {
            return "any other target".to_owned();
        }
        let several = spec.several();
        let (prefix, named) = if spec.kind == TargetKind::SpellOrPermanent
            && let Filter::AnyOf(branches) = spec.filter
            && branches.iter().any(|&branch| in_stack(branch))
        {
            let each: Vec<String> = branches
                .iter()
                .map(|&branch| {
                    let branch_kind = if in_stack(branch) {
                        Kind::Spell
                    } else {
                        Kind::Permanent
                    };
                    let one = self.noun(branch, branch_kind);
                    if several {
                        one.plural(branch_kind)
                    } else {
                        one.singular(branch_kind)
                    }
                })
                .collect();
            ("", list(&each, "or"))
        } else {
            let mut noun = self.noun(spec.filter, kind);
            if spec.whose_carried {
                // The player an attack trigger carries is the defending player (see CR 508.5).
                let attacks = self
                    .trigger
                    .is_some_and(|trigger| trigger.event == crate::TriggerEvent::Attacks);
                let who = if attacks {
                    "defending player"
                } else {
                    "that player"
                };
                noun.suffix(format!("{who} controls"));
            }
            let named = if several {
                noun.phrase_joined(kind, true, "and/or")
            } else {
                noun.singular(kind)
            };
            (prefix, named)
        };
        let other = if spec.other {
            if spec.count == 1 && !spec.optional {
                "another "
            } else {
                "other "
            }
        } else {
            ""
        };
        let count = match (spec.optional, spec.count) {
            (true, _) if spec.up_to_x => "up to X ".to_owned(),
            (true, _) if spec.up_to_carried => "up to that many ".to_owned(),
            (true, n) => format!("up to {} ", crate::render::words::number(n)),
            (false, 1) => String::new(),
            (false, n) => format!("{} ", crate::render::words::number(n)),
        };
        // "Target spell or ability": the filter names the spells.
        let abilities = match (spec.kind, several) {
            (TargetKind::SpellOrAbility, false) => " or ability",
            (TargetKind::SpellOrAbility, true) => " or abilities",
            _ => "",
        };
        // "With a single target" (see CR 115.9a).
        let single = if spec.single_target {
            " with a single target"
        } else {
            ""
        };
        format!("{count}{other}target {prefix}{named}{abilities}{single}")
    }

    /// What the word "target" may choose, without the word: "creature or Vehicle", as an
    /// Aura's "Enchant creature or Vehicle" says it
    /// ([CR 702.5a](https://yawgatog.com/resources/magic-rules/#R7025a)).
    pub(in crate::render) fn target_noun(&mut self, spec: TargetSpec) -> String {
        let kind = match spec.kind {
            TargetKind::Spell
            | TargetKind::SpellOrTriggeredAbility
            | TargetKind::SpellOrAbility => Kind::Spell,
            TargetKind::GraveyardCard => Kind::Card(Some(Zone::Graveyard)),
            TargetKind::Player => Kind::Player,
            TargetKind::Ability | TargetKind::ActivatedAbility | TargetKind::TriggeredAbility => {
                Kind::Ability(spec.kind.abilities().expect("an ability"))
            }
            TargetKind::Permanent
            | TargetKind::SpellOrPermanent
            | TargetKind::PermanentOrPlayer => Kind::Permanent,
        };
        let noun = self.noun(spec.filter, kind);
        noun.singular(kind)
    }
}
