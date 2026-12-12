//! Which instructions Oracle text joins into one sentence: with ", then" or with "and".

use super::Ctx;
use crate::effect::{Effect, Objects, Players};
use crate::{Keywords, Modification, SpecIx, TargetSpec};

impl Ctx {
    /// Joins a control change, untap and haste grant for one target creature.
    pub(super) fn control_and_haste(&mut self, effects: &[Effect]) -> Option<String> {
        let [
            gain @ Effect::Modify {
                objects: Objects::Target(spec),
                modifications: [Modification::Control],
                ..
            },
            Effect::Untap(untapped),
            grant @ Effect::Modify {
                objects: granted,
                modifications: [Modification::AddKeywords(Keywords::HASTE)],
                ..
            },
        ] = effects
        else {
            return None;
        };
        if *untapped != Objects::Target(*spec)
            || *untapped != *granted
            || self.targets.get(spec.index()) != Some(&TargetSpec::creature())
        {
            return None;
        }
        let gain = self.effect(gain).join(" ");
        let grant = self.effect(grant).join(" ");
        Some(format!("{gain}, untap that creature, and {grant}"))
    }
}

impl Ctx {
    /// The lead-in when an instruction names a target before any earlier instruction did:
    /// "choose up to one target creature you don't control with flying. This creature gets
    /// +X/+0 until end of turn, then you may have it fight that creature". Oracle text says a
    /// target in a "choose" clause when the first instruction is about something else, as
    /// Kraul Harpooner's and Subtlety's do. Only a later fight needs it, because a fight says
    /// "that creature"; any other instruction names its own target ("Damage can't be prevented
    /// this turn. Stomp deals 2 damage to any target"). `None` when the first instruction names
    /// the ability's first target, or no later fight does.
    pub(super) fn choose_unmentioned_target(&mut self, effects: &[Effect]) -> Option<String> {
        let first = SpecIx::new(0);
        let [before, after @ ..] = effects else {
            return None;
        };
        if self.mentioned.first() != Some(&false)
            || names_target(before, first)
            || !after.iter().any(|effect| fights_target(effect, first))
        {
            return None;
        }
        self.target(first).map(|phrase| format!("choose {phrase}"))
    }
}

/// Whether `effect`, or an instruction inside it that is optional, is a fight with the target `ix`.
fn fights_target(effect: &Effect, ix: SpecIx) -> bool {
    if let Effect::May { effect, .. } = effect {
        return fights_target(effect, ix);
    }
    if let Effect::Sequence(effects) = effect {
        return effects.iter().any(|effect| fights_target(effect, ix));
    }
    matches!(effect, Effect::Fight(_, Objects::Target(n)) if *n == ix)
}

/// Whether `effect`, or an instruction inside it that is optional, acts on the target `ix`.
fn names_target(effect: &Effect, ix: SpecIx) -> bool {
    if let Effect::May { effect, .. } = effect {
        return names_target(effect, ix);
    }
    if let Effect::Sequence(effects) = effect {
        return effects.iter().any(|effect| names_target(effect, ix));
    }
    let operands = effect.operands();
    [operands.objects, operands.to]
        .into_iter()
        .flatten()
        .any(|objects| *objects == Objects::Target(ix))
}

impl Ctx {
    /// Joins tapping several targets and putting counters on them: "tap up to that many target
    /// creatures and put a stun counter on each of them", as Seasoned Cryomancer says. One
    /// target keeps two sentences, as Kaito, Bane of Nightmares's "Tap target creature. Put two
    /// stun counters on it."
    pub(super) fn tap_and_counters(&mut self, effects: &[Effect]) -> Option<String> {
        let [
            tap @ Effect::Tap(Objects::Target(spec)),
            Effect::AddCounters {
                objects: Objects::Target(on),
                kind,
                count,
            },
        ] = effects
        else {
            return None;
        };
        if on != spec || !self.targets.get(spec.index()).is_some_and(|t| t.several()) {
            return None;
        }
        let tap = self.effect(tap).join(" ");
        let name = kind.name();
        let counters = self.count_of(
            *count,
            &format!("{name} counter"),
            &format!("{name} counters"),
        );
        Some(format!("{tap} and put {counters} on each of them"))
    }
}

/// Whether Oracle text joins two instructions with ", then": "draw a card, then discard a
/// card", "shuffles ... into their library, then draws seven cards".
pub(super) fn joined_by_then(before: &Effect, after: &Effect) -> bool {
    if let (Effect::Exile(_), Effect::PutOntoBattlefield(onto)) = (before, after) {
        return onto.objects == Objects::Those;
    }
    matches!(
        (before, after),
        (
            Effect::Draw { .. },
            Effect::Discard { .. } | Effect::PutBack { .. }
        ) | (
            Effect::Discard { .. } | Effect::ShuffleInto { .. } | Effect::PutAnyOnBottom { .. },
            Effect::Draw { .. }
        ) | (
            // "You get X {E}, then you may pay any amount of {E}".
            Effect::AddPlayerCounters { .. },
            Effect::MayPayAnyCounters { .. }
        ) | (
            // "Target player scries X, then draws a card".
            Effect::Scry { .. },
            Effect::Draw { .. }
        ) | (
            Effect::Exile(Objects::InZoneOf { .. }),
            Effect::ShuffleInto { .. }
        ) | (
            // "Choose a card name, then target player mills a card".
            Effect::ChooseValue { .. },
            Effect::Mill { .. } | Effect::Reveal(_)
        ) | (
            // "Create a creature token, then mill a card."
            Effect::CreateTokens {
                player: Players::You,
                ..
            },
            Effect::Mill {
                player: Players::You,
                ..
            }
        ) | (
            // "This creature gets +X/+0 until end of turn, then you may have it fight that
            // creature."
            Effect::Modify { .. },
            Effect::May {
                effect: Effect::Fight(..),
                ..
            }
        ) | (
            // "Exile Jace, then return him to the battlefield transformed".
            Effect::Exile(Objects::This),
            Effect::ReturnTransformed {
                cards: Objects::This | Objects::Those,
                ..
            }
        )
    )
}

/// Whether Oracle text joins two instructions with "and": a player losing life and you
/// gaining it, one player gaining life and getting counters, creating tokens and exiling cards,
/// or putting counters on something and drawing a card (Yawgmoth, Thran Physician).
pub(super) fn joined_by_and(before: &Effect, after: &Effect) -> bool {
    if let (
        Effect::GainLife { player: first, .. },
        Effect::AddPlayerCounters { player: second, .. },
    ) = (before, after)
    {
        return first == second;
    }
    matches!(
        (before, after),
        (
            Effect::LoseLife { .. },
            Effect::GainLife {
                player: Players::You,
                ..
            }
        ) | (
            Effect::CreateTokens {
                player: Players::You,
                ..
            },
            Effect::Exile(_)
        ) | (
            // "Create a tapped 4/4 Beast creature token and untap this creature."
            Effect::CreateTappedTokens {
                player: Players::You,
                ..
            },
            Effect::Untap(Objects::This)
        ) | (
            Effect::ReturnToHand(Objects::This),
            Effect::Venture {
                player: Players::You
            }
        ) | (
            // "Put a -1/-1 counter on up to one target creature and draw a card".
            Effect::AddCounters {
                objects: Objects::Target(_),
                ..
            },
            Effect::Draw {
                player: Players::You,
                ..
            }
        ) | (
            // "You gain 3 life and draw a card", "you gain 1 life and scry 1".
            Effect::GainLife {
                player: Players::You,
                ..
            },
            Effect::Draw {
                player: Players::You,
                ..
            } | Effect::Scry {
                player: Players::You,
                ..
            }
        )
    )
}
