//! What a prevention shield and a replacement of damage say: "prevent the next 4 damage that
//! would be dealt to any target this turn", "the next time a red source of your choice would
//! deal damage to you this turn, prevent that damage".

use super::Ctx;
use super::filters::Kind;
use super::words::number;
use crate::effect::{Objects, Players, PreventSide, Prevention, Recipients};
use crate::filter::Filter;

impl Ctx {
    /// Who is dealt damage: "you", "target creature", "any target".
    pub(super) fn recipients(&mut self, to: Recipients) -> String {
        match to {
            Recipients::Divided { .. } => unreachable!("division is only used to deal damage"),
            Recipients::Players(players) => self.player(players),
            Recipients::Permanents(objects) => self.objects(objects),
            // "Any target": the one target, said once.
            Recipients::Both(Players::Target(a), Objects::Target(b)) if a == b => {
                self.objects(Objects::Target(b))
            }
            Recipients::Both(players, objects) => {
                format!("{} and {}", self.objects(objects), self.player(players))
            }
        }
    }

    /// The clause of an [`crate::Effect::PreventDamage`].
    pub(super) fn prevention(
        &mut self,
        to: Recipients,
        prevention: Prevention,
        from: Option<&'static Filter>,
        side: PreventSide,
        combat_only: bool,
    ) -> String {
        let subject = match (prevention, to) {
            (Prevention::All, Recipients::Permanents(Objects::Target(n)))
                if let Some(spec) = self.targets.get(n.index()).copied()
                    && !spec.several() =>
            {
                self.target(n)
                    .unwrap_or_else(|| self.noun(spec.filter, Kind::Permanent).that_permanent())
            }
            _ => self.recipients(to),
        };
        let damage = if combat_only {
            "combat damage"
        } else {
            "damage"
        };
        let dealt = match side {
            PreventSide::To => "dealt to",
            PreventSide::By => "dealt by",
            PreventSide::ToAndBy => "dealt to and dealt by",
        };
        let source = from.map(|filter| {
            let noun = self.noun(*filter, Kind::Source).indefinite(Kind::Source);
            format!("{noun} of your choice")
        });
        let event = match (side, source.as_deref()) {
            (PreventSide::To, Some(source)) => {
                format!("{source} would deal to {subject}")
            }
            (_, Some(source)) => format!("would be {dealt} {subject} from {source}"),
            (_, None) => format!("would be {dealt} {subject}"),
        };
        match prevention {
            Prevention::All => format!("prevent all {damage} that {event} this turn"),
            Prevention::Next(n) => format!("prevent the next {n} {damage} that {event} this turn"),
            Prevention::NextTime if side == PreventSide::To => {
                let source = source.as_deref().unwrap_or("a source");
                format!(
                    "the next time {source} would deal {damage} to {subject} this turn, prevent that \
                     damage"
                )
            }
            Prevention::NextTime => {
                format!("the next time {damage} {event} this turn, prevent that damage")
            }
        }
    }
}

impl Ctx {
    /// The clause of a static prevention of all damage to players
    /// ([`crate::Replaced::DamageTo`]): "prevent all damage that would be dealt to you".
    pub(super) fn prevented_to(&mut self, players: Players) -> String {
        format!(
            "prevent all damage that would be dealt to {}",
            self.player(players)
        )
    }
}

/// The clause of a replacement that multiplies damage ([`crate::Rewrite::Multiply`]): "if a
/// source would deal damage to a permanent or player, it deals double that damage to that
/// permanent or player instead".
pub(super) fn multiplied(n: u8) -> String {
    let times = match n {
        2 => "double".to_owned(),
        3 => "triple".to_owned(),
        n => format!("{} times", number(n)),
    };
    format!(
        "if a source would deal damage to a permanent or player, it deals {times} that damage \
         to that permanent or player instead"
    )
}
