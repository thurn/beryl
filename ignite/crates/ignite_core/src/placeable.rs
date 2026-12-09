//! Whether any machine could ever take a ticket, judged against the machines the fleet declares
//! and the cloud's capability rather than against what is free now.
//!
//! Dispatch ([`crate::dispatch`]) infers the check families a ticket needs from the paths its
//! text names and requires one machine to run them all. On 2026-12-09 six tickets sat ready for
//! more than 20 hours while every machine reported "No eligible ticket": each named, by full
//! path, a file in the `dispatch_paths` of a macOS-only family and of a Linux-only family, so no
//! machine qualified, and nothing told the filer. The hub runs [`unplaceable`] when a ticket is
//! filed or edited, and stuck-epic upkeep runs it on ready tickets, so that such a ticket is
//! refused or reported with the reason.
//!
//! A machine's state does not matter here: a machine that is off or `checks-only` for an hour
//! will take tickets again, so a ticket that only it can take is placeable.

use crate::config::Os;
use crate::dispatch::{self, CloudFitRefusal, ReadyTicket};
use crate::needs::Capability;

/// The operating systems Ignite runs on, in the order reasons name them.
const SYSTEMS: [Os; 3] = [Os::Macos, Os::Linux, Os::Windows];

/// A machine the fleet declares: registered and not replaced, in any state.
#[derive(Clone, Copy, Debug)]
pub struct DeclaredMachine<'a> {
    pub name: &'a str,
    pub os: Os,
    /// The check families it runs; empty for every family its system supports.
    pub families: &'a [String],
    /// The capabilities it offers; `None` offers every one.
    pub offers: Option<&'a [String]>,
    /// The providers its workers run; empty when it has not said, which admits any provider pin.
    pub providers: &'a [String],
}

/// What the cloud pseudo-machine can do, from `[pool.cloud]`. It runs Linux.
#[derive(Clone, Copy, Debug)]
pub struct CloudCapability<'a> {
    /// The pseudo-machine's name, which a `machine:` pin names to send a ticket to the cloud.
    pub name: &'a str,
    /// The families it runs: those whose platforms include Linux, less `[pool.cloud] skips`.
    pub families: &'a [String],
    pub refuse_paths: &'a [String],
    /// The capabilities it offers; `None` offers every one.
    pub offers: Option<&'a [String]>,
    /// The providers that run cloud sessions.
    pub providers: &'a [&'a str],
}

/// Every place a ticket could go.
#[derive(Clone, Copy, Debug)]
pub struct Fleet<'a> {
    pub machines: &'a [DeclaredMachine<'a>],
    /// `None` when no `[pool.cloud]` is configured.
    pub cloud: Option<CloudCapability<'a>>,
}

/// Why no declared machine nor the cloud could take `ticket`, or `None` when one could.
///
/// `source` names what brought a required family in, given its name: the named path or the
/// label, already formatted, such as `` `tools/a.py` `` or `` label `check:x` ``. The reason
/// names each conflicting family, the systems it runs on and its source; a pin to a machine the
/// fleet does not declare; or, for each machine the pins admit, what it lacks.
pub fn unplaceable(
    ticket: &ReadyTicket,
    source: impl Fn(&str) -> String,
    fleet: &Fleet<'_>,
) -> Option<String> {
    let admitted: Vec<&DeclaredMachine<'_>> = fleet
        .machines
        .iter()
        .filter(|machine| ticket.pins.admits_machine(machine.name))
        .collect();
    let cloud = fleet
        .cloud
        .as_ref()
        .filter(|cloud| ticket.pins.admits_machine(cloud.name));
    if admitted
        .iter()
        .any(|machine| machine_refusal(ticket, machine, &source).is_none())
        || cloud.is_some_and(|cloud| cloud_refusal(ticket, cloud, &source).is_none())
    {
        return None;
    }
    let mut reasons = Vec::new();
    if let Some(pin) = &ticket.pins.machine
        && admitted.is_empty()
        && cloud.is_none()
    {
        reasons.push(format!(
            "it is pinned to machine {pin}, which the fleet does not declare"
        ));
    } else if let Some(conflict) = system_conflict(ticket, &source) {
        reasons.push(conflict);
    } else if admitted.is_empty() && ticket.pins.machine.is_none() {
        reasons.push("the fleet declares no machine".to_owned());
    } else {
        reasons.extend(admitted.iter().filter_map(|machine| {
            machine_refusal(ticket, machine, &source)
                .map(|why| format!("{} ({}) {why}", machine.name, machine.os.as_str()))
        }));
    }
    if let Some(cloud) = cloud
        && let Some(why) = cloud_refusal(ticket, cloud, &source)
    {
        reasons.push(format!("the cloud {why}"));
    }
    Some(format!(
        "no declared machine or the cloud could ever take it: {}",
        reasons.join("; ")
    ))
}

/// The conflict among the ticket's required families and its `needs_os` that no operating
/// system resolves, if there is one.
fn system_conflict(ticket: &ReadyTicket, source: &impl Fn(&str) -> String) -> Option<String> {
    if let Some(os) = ticket.needs_os {
        let unfit: Vec<&dispatch::RequiredFamily> = ticket
            .families
            .iter()
            .filter(|family| !family.platforms.supports(os))
            .collect();
        return (!unfit.is_empty()).then(|| {
            format!(
                "it needs {} (needs_os), but it requires {}, which never run there",
                os.as_str(),
                describe(&unfit, source)
            )
        });
    }
    if SYSTEMS
        .iter()
        .any(|&os| ticket.families.iter().all(|f| f.platforms.supports(os)))
    {
        return None;
    }
    let restricted: Vec<&dispatch::RequiredFamily> = ticket
        .families
        .iter()
        .filter(|family| !SYSTEMS.iter().all(|&os| family.platforms.supports(os)))
        .collect();
    Some(format!(
        "no operating system runs every check family it requires: {}",
        describe(&restricted, source)
    ))
}

/// What keeps `machine` from taking the ticket, or `None` when nothing does.
fn machine_refusal(
    ticket: &ReadyTicket,
    machine: &DeclaredMachine<'_>,
    source: &impl Fn(&str) -> String,
) -> Option<String> {
    if let Some(os) = ticket.needs_os
        && os != machine.os
    {
        return Some(format!("does not run {} (needs_os)", os.as_str()));
    }
    let unfit = dispatch::unfit_families(ticket, machine.os, machine.families);
    if !unfit.is_empty() {
        let unfit: Vec<&dispatch::RequiredFamily> = ticket
            .families
            .iter()
            .filter(|family| unfit.contains(&family.name.as_str()))
            .collect();
        return Some(format!("does not run {}", describe(&unfit, source)));
    }
    if let Some(provider) = &ticket.pins.provider
        && !machine.providers.is_empty()
        && !machine
            .providers
            .iter()
            .any(|offered| ticket.pins.admits_provider(offered))
    {
        return Some(format!("runs no {provider} worker (provider pin)"));
    }
    ticket
        .unmet_need(machine.offers)
        .map(|capability| format!("does not offer {}", need(ticket, capability)))
}

/// What keeps the cloud from taking the ticket, or `None` when nothing does.
fn cloud_refusal(
    ticket: &ReadyTicket,
    cloud: &CloudCapability<'_>,
    source: &impl Fn(&str) -> String,
) -> Option<String> {
    if let Some(provider) = &ticket.pins.provider
        && !cloud
            .providers
            .iter()
            .any(|offered| ticket.pins.admits_provider(offered))
    {
        return Some(format!("runs no {provider} session (provider pin)"));
    }
    if let Some(capability) = ticket.unmet_need(cloud.offers) {
        return Some(format!("does not offer {}", need(ticket, capability)));
    }
    dispatch::cloud_fit_refusal(ticket, Os::Linux, cloud.families, cloud.refuse_paths).map(
        |refusal| match refusal {
            CloudFitRefusal::NeedsOs(os) => {
                format!("runs only linux, and it needs {} (needs_os)", os.as_str())
            }
            CloudFitRefusal::RefusedPath(file) => {
                format!("refuses `{file}`, which matches [pool.cloud] refuse_paths")
            }
            CloudFitRefusal::RefusedSavedPath(file) => format!(
                "refuses `{file}`, which its saved branch changes and which matches \
                 [pool.cloud] refuse_paths"
            ),
            CloudFitRefusal::UnfitFamilies(unfit) => {
                let unfit: Vec<&dispatch::RequiredFamily> = ticket
                    .families
                    .iter()
                    .filter(|family| unfit.contains(&family.name.as_str()))
                    .collect();
                format!("cannot run {}", describe(&unfit, source))
            }
        },
    )
}

/// A capability the ticket needs, with where the need comes from.
fn need(ticket: &ReadyTicket, capability: &Capability) -> String {
    match ticket
        .needs
        .iter()
        .find(|need| &need.capability == capability)
    {
        Some(need) => format!("{capability} ({})", need.source),
        None => capability.to_string(),
    }
}

/// Each family with the systems it runs on and what brought it in, such as
/// `` `native-package` (macos only, from `client/a.rs`) ``.
fn describe(families: &[&dispatch::RequiredFamily], source: &impl Fn(&str) -> String) -> String {
    families
        .iter()
        .map(|family| {
            let systems: Vec<&str> = SYSTEMS
                .iter()
                .filter(|&&os| family.platforms.supports(os))
                .map(|os| os.as_str())
                .collect();
            let systems = match systems.as_slice() {
                [] => "no system".to_owned(),
                [one] => format!("{one} only"),
                more => more.join(", "),
            };
            format!(
                "`{}` ({systems}, from {})",
                family.name,
                source(&family.name)
            )
        })
        .collect::<Vec<_>>()
        .join(" and ")
}

#[cfg(test)]
#[path = "placeable_tests.rs"]
mod tests;
