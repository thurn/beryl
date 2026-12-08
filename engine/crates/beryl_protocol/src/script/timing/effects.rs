//! Select a step's effects from the conventions and resolve their subjects and timing.

use super::conventions::{Band, Conventions, curve};
use super::{Edge, StepEffect, band_of, carried, case_of, cases, mill};
use crate::script::{Act, Stream, Subject, Table};

/// The effects the step `act` begins, which finds the table `found`: its verb's that fit it
/// and do not leave its case out (`except`: a land played lands with no flash, as Arena's
/// does), and only its case's own where the case has any (a card that leaves for exile is lost
/// in light, and does not break up besides).
pub fn effects_of(act: &Act, found: &Table, before: Option<&Act>) -> Vec<StepEffect> {
    effects_for(act, None, found, before)
}

pub(super) fn effects_for(
    act: &Act,
    responsible: Option<Subject>,
    found: &Table,
    before: Option<&Act>,
) -> Vec<StepEffect> {
    let case = case_of(act, found, &[]);
    let data = Conventions::get();
    let band = band_of(act, found, before).map(|band| data.strike(band));
    let duration = band.map_or_else(|| data.timing(act.verb(), case).duration, |b| b.duration);
    let mut effects = effects_in(act, case, None, duration, band);
    if case == Some("crew resolves") {
        let vehicle = cases::crew_source(act, found);
        for effect in &mut effects {
            effect.on = vehicle;
        }
    } else if case == Some("spell copy") {
        let source = cases::spell_copy_source(act, responsible, found);
        for effect in &mut effects {
            effect.on = source;
        }
    }
    effects
}

/// [`effects_of`] for a step of `case` whose cause is `responsible`, which lasts `duration`. An
/// effect the data puts `on` the `cause` is on it, and one that takes its `tint` from it is drawn in its
/// colors. One that begins as a bolt lands (`lands`) and names no time of its own lasts the rest
/// of the step.
pub(super) fn effects_in(
    act: &Act,
    case: Option<&str>,
    responsible: Option<Subject>,
    duration: f64,
    band: Option<Band>,
) -> Vec<StepEffect> {
    let data = Conventions::get();
    let into = carried(act).map(|object| object.zone);
    let fit: Vec<_> = data
        .uses(act.verb())
        .iter()
        .filter(|used| {
            used.case.as_deref().is_none_or(|own| Some(own) == case)
                && used.into.is_none_or(|zone| Some(zone) == into)
                && !case.is_some_and(|case| used.except.iter().any(|left| left == case))
        })
        .collect();
    let own: Vec<_> = fit
        .iter()
        .copied()
        .filter(|used| used.case.is_some())
        .collect();
    // A streak lands on a card, an ability, a life total or a mana pool. A player's pool
    // can also be the source of a mana streak.
    let struck = match act {
        Act::Strike { to, .. } | Act::Streak { to, .. } => Some(*to),
        _ => None,
    };
    // What a strike leaves is the creature that strikes.
    let source = match act {
        Act::Strike { source, .. } => Some(Subject::Object { slot: *source }),
        Act::Streak {
            from: Some(from),
            stream,
            ..
        } if matches!(stream, Stream::Mana { .. }) || !matches!(from, Subject::Player { .. }) => {
            Some(*from)
        }
        _ => None,
    };
    let chosen = if own.is_empty() { fit } else { own };
    chosen
        .into_iter()
        .filter_map(|used| {
            let look = data.look(&used.effect)?;
            let on = match used.on.as_deref() {
                None => None,
                Some("struck") => Some(struck?),
                Some("source") => Some(source?),
                Some("cause") => Some(responsible?),
                Some("library") => Some(Subject::Player {
                    player: match act {
                        Act::Set {
                            fact:
                                crate::script::Fact::Library { player, .. }
                                | crate::script::Fact::ShuffledLibrary { player, .. },
                        }
                        | Act::Affect {
                            subject: Subject::Player { player },
                            ..
                        } => *player,
                        _ => mill::library(act)?,
                    },
                }),
                Some(_) => return None,
            };
            let tint = match used.tint.as_deref() {
                None => None,
                Some("cause") => Some(responsible?),
                Some(_) => return None,
            };
            let into = match used.when.as_str() {
                "blow" => Some(band?.hit),
                "dash" => Some(band?.poise),
                "lands" => Some(data.lands()),
                _ => None,
            };
            let rest = (used.when == "lands").then(|| duration * (1.0 - data.lands()));
            Some(StepEffect {
                name: used.effect.clone(),
                when: if used.when == "end" {
                    Edge::End
                } else {
                    Edge::Start
                },
                on,
                tint,
                into,
                duration: look.duration.or(rest),
                delay: used.delay.or(look.delay).unwrap_or(0.0),
                curve: curve(look.curve.as_deref()),
            })
        })
        .collect()
}
