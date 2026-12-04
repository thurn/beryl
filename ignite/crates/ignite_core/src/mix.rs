//! Chooses a provider at reservation time from fleet load and the asking machine's offers.

use std::cmp::Ordering;

use crate::fleet::ProviderSetting;
use crate::plan_usage::{Hold, model_for_tier};
use crate::protocol::hub::ProviderOffer;

#[derive(Clone, Debug, PartialEq)]
pub struct ProviderLoad {
    pub name: String,
    pub setting: ProviderSetting,
    pub in_progress: u32,
    pub holds: Vec<Hold>,
}

/// Pick the least loaded provider per unit of share. A provider with a share of zero takes only
/// tickets pinned to it. A fallback provider is chosen only when no provider without the flag
/// fits, so per-token billing covers the gap while every plan provider is held and nothing else.
/// If none fits, explain each provider's blocker.
pub fn choose<'a>(
    loads: &'a [ProviderLoad],
    offered: &[ProviderOffer],
    tier: Option<&str>,
    pinned: Option<&str>,
) -> Result<&'a str, String> {
    let mut best = None;
    let mut best_fallback = None;
    let mut reasons = Vec::new();
    for load in loads {
        let offer = offered.iter().find(|offer| offer.name == load.name);
        let slot = if load.setting.fallback {
            &mut best_fallback
        } else {
            &mut best
        };
        match blocker(load, offer, tier, pinned) {
            Some(reason) => reasons.push(reason),
            None if slot.is_none_or(|other| compare(load, other).is_lt()) => *slot = Some(load),
            None => {}
        }
    }
    best.or(best_fallback)
        .map(|load: &ProviderLoad| load.name.as_str())
        .ok_or_else(|| {
            if reasons.is_empty() {
                "no provider has a CLI on this machine".to_owned()
            } else {
                reasons.sort_unstable();
                reasons.join("; ")
            }
        })
}

fn compare(first: &ProviderLoad, second: &ProviderLoad) -> Ordering {
    let first_share = first.setting.share;
    let second_share = second.setting.share;
    // Compare ratios exactly by cross multiplying. A product of two u32s fits in u64.
    let first_weighted = u64::from(first.in_progress) * u64::from(second_share);
    let second_weighted = u64::from(second.in_progress) * u64::from(first_share);
    first_weighted
        .cmp(&second_weighted)
        .then_with(|| second_share.cmp(&first_share))
        .then_with(|| first.name.cmp(&second.name))
}

fn blocker(
    load: &ProviderLoad,
    offer: Option<&ProviderOffer>,
    tier: Option<&str>,
    pinned: Option<&str>,
) -> Option<String> {
    let name = &load.name;
    if pinned.is_some_and(|pin| !pin.eq_ignore_ascii_case(name)) {
        return Some(format!("{name} is excluded by the provider pin"));
    }
    // A pin to another provider returned above, so a pin here names this provider.
    if !load.setting.takes_ticket(pinned.is_some()) {
        return Some(format!("{name} is {}", load.setting.state()));
    }
    let Some(offer) = offer else {
        return Some(format!("{name} has no CLI on this machine"));
    };
    if let Some(tier) = tier
        && !offer.tiers.iter().any(|offered| offered == tier)
    {
        return Some(format!("{name} does not run tier {tier}"));
    }
    let model = model_for_tier(name, tier, &offer.model_ids, offer.default_model.as_deref());
    load.holds
        .iter()
        .find(|hold| hold.holds_model(model))
        .map(|hold| match &hold.resets_at {
            Some(reset) => format!("{name} is held until {reset} ({})", hold.label),
            None => format!("{name} is on a usage hold ({})", hold.describe()),
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load(name: &str, fallback: bool, held: bool) -> ProviderLoad {
        ProviderLoad {
            name: name.to_owned(),
            setting: ProviderSetting {
                share: 100,
                fallback,
                ..ProviderSetting::default()
            },
            in_progress: 0,
            holds: if held {
                vec![Hold {
                    label: "weekly".to_owned(),
                    percent_used: 100.0,
                    resets_at: None,
                    family: None,
                }]
            } else {
                Vec::new()
            },
        }
    }

    fn offer(name: &str) -> ProviderOffer {
        ProviderOffer {
            name: name.to_owned(),
            tiers: vec!["light".to_owned()],
            model_ids: std::collections::BTreeMap::new(),
            default_model: None,
        }
    }

    #[test]
    fn a_fallback_provider_takes_work_only_when_every_other_provider_is_blocked() {
        let offers = [offer("api"), offer("plan")];
        // The fallback has fewer tickets per share, but a plan provider with room wins.
        let mut loads = [load("api", true, false), load("plan", false, false)];
        loads[1].in_progress = 5;
        assert_eq!(choose(&loads, &offers, Some("light"), None), Ok("plan"));

        let loads = [load("api", true, false), load("plan", false, true)];
        assert_eq!(choose(&loads, &offers, Some("light"), None), Ok("api"));

        let loads = [load("api", true, true), load("plan", false, true)];
        assert!(choose(&loads, &offers, Some("light"), None).is_err());
    }

    #[test]
    fn a_ticket_pinned_to_a_fallback_provider_goes_to_it() {
        let offers = [offer("api"), offer("plan")];
        let loads = [load("api", true, false), load("plan", false, false)];
        assert_eq!(choose(&loads, &offers, None, Some("api")), Ok("api"));
    }
}
