//! The keyword lines of devour, exploit and fabricate, with Oracle's reminder text, and
//! devour's rule as clauses where no keyword line says it.

use super::{Ability, Behavior, Ctx, Effect, Filter, TriggerEvent};
use crate::ability::devour_of;
use crate::effect::KeywordEffect;
use crate::render::filters::Kind;
use crate::render::words::{counted, number};

impl Ctx {
    /// The keyword line of devour, exploit or fabricate, or `None` for any other ability.
    pub(super) fn entry_keyword_line(
        &mut self,
        ability: &Ability,
        reminder: bool,
    ) -> Option<String> {
        if let Some((per, filter)) = ability.replacement().and_then(devour_of) {
            return Some(self.devour_line(per, filter, reminder));
        }
        if let Some(line) = self.backup_line(ability, reminder) {
            return Some(line);
        }
        let enters = ability
            .trigger()
            .is_some_and(|trigger| trigger.is_this(TriggerEvent::Enters));
        let Behavior::Data(effect) = ability.body() else {
            return None;
        };
        if !enters || ability.condition().is_some() {
            return None;
        }
        let Effect::Keyword(keyword) = *effect else {
            return None;
        };
        match *keyword {
            KeywordEffect::Exploit => Some(if reminder {
                "Exploit (When this creature enters, you may sacrifice a creature.)".to_owned()
            } else {
                "Exploit".to_owned()
            }),
            KeywordEffect::Fabricate { count, .. } => Some(if reminder {
                format!(
                    "Fabricate {count} (When this creature enters, {}.)",
                    fabricate_choice(count)
                )
            } else {
                format!("Fabricate {count}")
            }),
            KeywordEffect::Bolster { .. }
            | KeywordEffect::Blight { .. }
            | KeywordEffect::Connive { .. }
            | KeywordEffect::Learn(_)
            | KeywordEffect::Clash { .. }
            | KeywordEffect::ExileFaceDown(_)
            | KeywordEffect::ExiledIfItLeaves(_)
            | KeywordEffect::Populate { .. }
            | KeywordEffect::Incubate { .. }
            | KeywordEffect::CreateAttached { .. }
            | KeywordEffect::Echo
            | KeywordEffect::Pair { .. }
            | KeywordEffect::BecomeRenowned(_)
            | KeywordEffect::BecomeSaddled(_) => None,
        }
    }

    /// "Devour 2 (As this creature enters, you may sacrifice any number of creatures. It enters
    /// with twice that many +1/+1 counters on it.)", or "Devour artifact 1" with the quality.
    fn devour_line(&mut self, per: u8, filter: &Filter, reminder: bool) -> String {
        let (quality, those) = self.devoured_nouns(filter);
        let keyword = match quality {
            Some(quality) => format!("Devour {quality} {per}"),
            None => format!("Devour {per}"),
        };
        if !reminder {
            return keyword;
        }
        format!(
            "{keyword} (As this creature enters, you may sacrifice any number of {those}. It \
             enters with {} +1/+1 counters on it.)",
            times_that_many(per)
        )
    }

    /// Devour's rule as clauses, for a replacement no keyword line says.
    pub(in crate::render) fn devour_clauses(
        &mut self,
        this: &str,
        per: u8,
        filter: &Filter,
    ) -> Vec<String> {
        let (_, those) = self.devoured_nouns(filter);
        vec![
            format!("as {this} enters, you may sacrifice any number of {those}"),
            format!(
                "it enters with {} +1/+1 counters on it",
                times_that_many(per)
            ),
        ]
    }

    /// The quality devour names, `None` for creatures, and the plural of what it sacrifices.
    fn devoured_nouns(&mut self, filter: &Filter) -> (Option<String>, String) {
        let noun = self.noun(*filter, Kind::Permanent);
        let creatures = matches!(filter, Filter::Types(crate::Types::CREATURE));
        let quality = (!creatures).then(|| noun.singular(Kind::Permanent));
        (quality, noun.plural(Kind::Permanent))
    }
}

/// "that many", "twice that many", "three times that many".
fn times_that_many(per: u8) -> String {
    match per {
        1 => "that many".to_owned(),
        2 => "twice that many".to_owned(),
        n => format!("{} times that many", number(n)),
    }
}

/// Fabricate's choice as its reminder text words it, "put a +1/+1 counter on it or create a
/// 1/1 colorless Servo artifact creature token", with the number spelled out above one.
pub(in crate::render) fn fabricate_choice(count: u8) -> String {
    let counters = counted(count, "+1/+1 counter", "+1/+1 counters");
    let servos = counted(
        count,
        "1/1 colorless Servo artifact creature token",
        "1/1 colorless Servo artifact creature tokens",
    );
    format!("put {counters} on it or create {servos}")
}
