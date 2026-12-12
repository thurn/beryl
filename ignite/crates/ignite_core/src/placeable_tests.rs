use crate::config::Os;
use crate::dispatch::{ReadyTicket, RequiredFamily, SavedWork, TicketKind};
use crate::manifest::{AnyPlatform, Platforms};
use crate::needs::{Capability, Need, NeedSource};
use crate::pins::Pins;
use crate::shares::Group;
use crate::time::Timestamp;

use super::{CloudCapability, DeclaredMachine, Fleet, unplaceable};

fn ticket(families: &[(&str, Platforms)]) -> ReadyTicket {
    ReadyTicket {
        id: "T1".parse().unwrap(),
        kind: TicketKind::Ordinary,
        holds_tip: false,
        saved_work: SavedWork::None,
        epic: Group::General,
        allocation: 100,
        inherited_weight: None,
        chain: 0,
        created_at: Timestamp::from_millis(1_000),
        labels: Vec::new(),
        expected_cores: 0.5,
        needs_build_slot: false,
        families: families
            .iter()
            .map(|(name, platforms)| RequiredFamily {
                name: (*name).to_owned(),
                platforms: platforms.clone(),
            })
            .collect(),
        explicit_families: false,
        files: vec!["client/host/main.rs".to_owned()],
        saved_files: Vec::new(),
        saving: None,
        pins: Pins::default(),
        needs_os: None,
        needs: Vec::new(),
    }
}

fn only(os: Os) -> Platforms {
    Platforms::Each(vec![os])
}

fn source(family: &str) -> String {
    format!("`{family}/input.rs`")
}

const MAC: DeclaredMachine<'static> = DeclaredMachine {
    name: "mac",
    os: Os::Macos,
    families: &[],
    offers: None,
    providers: &[],
};

const LINUX: DeclaredMachine<'static> = DeclaredMachine {
    name: "box",
    os: Os::Linux,
    families: &[],
    offers: None,
    providers: &[],
};

fn fleet<'a>(machines: &'a [DeclaredMachine<'a>]) -> Fleet<'a> {
    Fleet {
        machines,
        cloud: None,
    }
}

#[test]
fn families_with_disjoint_systems_name_each_family_and_its_source() {
    let ticket = ticket(&[
        ("mac-package", only(Os::Macos)),
        ("linux-package", only(Os::Linux)),
        ("portable", Platforms::Any(AnyPlatform::Any)),
    ]);
    let reason = unplaceable(&ticket, source, &fleet(&[MAC, LINUX])).unwrap();
    assert!(
        reason.contains("no operating system runs every check family it requires"),
        "{reason}"
    );
    assert!(
        reason.contains("`mac-package` (macos only, from `mac-package/input.rs`)"),
        "{reason}"
    );
    assert!(
        reason.contains("`linux-package` (linux only, from `linux-package/input.rs`)"),
        "{reason}"
    );
    // A family every system runs is not part of the conflict.
    assert!(!reason.contains("portable"), "{reason}");
}

#[test]
fn a_required_system_no_family_runs_on_is_named() {
    let mut ticket = ticket(&[("linux-build", only(Os::Linux))]);
    ticket.needs_os = Some(Os::Macos);
    let reason = unplaceable(&ticket, source, &fleet(&[MAC, LINUX])).unwrap();
    assert!(reason.contains("it needs macos (needs_os)"), "{reason}");
    assert!(reason.contains("`linux-build` (linux only"), "{reason}");
}

#[test]
fn a_family_on_a_system_with_no_machine_lists_each_machine() {
    let ticket = ticket(&[("windows-only", only(Os::Windows))]);
    let reason = unplaceable(&ticket, source, &fleet(&[MAC, LINUX])).unwrap();
    assert!(
        reason.contains("mac (macos) does not run `windows-only`"),
        "{reason}"
    );
    assert!(
        reason.contains("box (linux) does not run `windows-only`"),
        "{reason}"
    );
    assert!(unplaceable(&ticket, source, &fleet(&[])).is_some());
}

#[test]
fn a_pin_to_a_declared_machine_is_placeable_and_one_to_an_unknown_machine_is_not() {
    let mut ticket = ticket(&[("mac-package", only(Os::Macos))]);
    ticket.pins.machine = Some("MAC".to_owned());
    assert_eq!(unplaceable(&ticket, source, &fleet(&[MAC, LINUX])), None);
    ticket.pins.machine = Some("gone".to_owned());
    let reason = unplaceable(&ticket, source, &fleet(&[MAC, LINUX])).unwrap();
    assert!(
        reason.contains("pinned to machine gone, which the fleet does not declare"),
        "{reason}"
    );
}

#[test]
fn a_capability_no_machine_offers_is_named_with_its_source() {
    let mut ticket = ticket(&[]);
    ticket.needs = vec![Need {
        capability: Capability::new("fleet"),
        source: NeedSource::Label,
    }];
    let offers = ["other".to_owned()];
    let machine = DeclaredMachine {
        offers: Some(&offers),
        ..MAC
    };
    let reason = unplaceable(&ticket, source, &fleet(&[machine])).unwrap();
    assert!(
        reason.contains("mac (macos) does not offer fleet (label)"),
        "{reason}"
    );
    assert_eq!(unplaceable(&ticket, source, &fleet(&[MAC])), None);
}

#[test]
fn the_cloud_takes_an_ordinary_ticket_unless_it_refuses_a_named_path() {
    let ticket = ticket(&[
        ("mac-package", only(Os::Macos)),
        ("linux-package", only(Os::Linux)),
    ]);
    let families = ["linux-package".to_owned()];
    let mut cloud = CloudCapability {
        name: "cloud",
        families: &families,
        refuse_paths: &[],
        offers: None,
        providers: &["claude"],
    };
    let machines = [MAC, LINUX];
    let with = |cloud| Fleet {
        machines: &machines,
        cloud: Some(cloud),
    };
    // An ordinary ticket leaves families the cloud does not run to tip verification.
    assert_eq!(unplaceable(&ticket, source, &with(cloud)), None);
    let refused = ["client/**".to_owned()];
    cloud.refuse_paths = &refused;
    let reason = unplaceable(&ticket, source, &with(cloud)).unwrap();
    assert!(
        reason.contains("the cloud refuses `client/host/main.rs`"),
        "{reason}"
    );
    assert!(reason.contains("`mac-package` (macos only"), "{reason}");
}
