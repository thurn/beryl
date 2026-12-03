//! Instruction counts of the present-cost benchmark (`beryl_bench::family`) with Gungraun:
//! `just count-gate --family <name>`. Both benchmarks run every family's paired rollouts in
//! full; `present` counts only the rollout's own transitions (`family::present_step`) and
//! `control` only the same transitions on the control states (`family::control_step`), so
//! building each control state and matching the choice in it are counted by neither. Their
//! ratio is the family's present cost. Valgrind needs Linux; elsewhere this is a stub.
//!
//! Adding a family: its name as a `#[bench::<name>(...)]` on both functions, matching
//! `family::FAMILIES`.

#[cfg(target_os = "linux")]
use {
    beryl_bench::callgrind::{Request, client_request},
    beryl_bench::family::{self, FamilyWorkload, TransitionSide},
    gungraun::prelude::*,
    gungraun::{Callgrind, EntryPoint},
    std::hint::black_box,
};

// On ARM64, Callgrind mistook successive calls to the same step function for recursion and
// kept collecting after the step. Toggle collection at the two explicit boundaries instead.
#[cfg(target_os = "linux")]
fn measure(w: &FamilyWorkload, side: TransitionSide) -> u64 {
    family::roll_paired_with_measurement(black_box(w), |transition, _| {
        if transition == side {
            client_request(Request::ToggleCollect);
        }
    })
    .paired
}

#[cfg(target_os = "linux")]
#[library_benchmark]
#[bench::exile_casts(FamilyWorkload::new("exile-casts"))]
#[bench::evoke(FamilyWorkload::new("evoke"))]
#[bench::graveyard_picks(FamilyWorkload::new("graveyard-picks"))]
#[bench::hand_attack(FamilyWorkload::new("hand-attack"))]
#[bench::mana_choices(FamilyWorkload::new("mana-choices"))]
#[bench::library_moves(FamilyWorkload::new("library-moves"))]
#[bench::surveil(FamilyWorkload::new("surveil"))]
#[bench::priced_mana(FamilyWorkload::new("priced-mana"))]
#[bench::doubling(FamilyWorkload::new("doubling"))]
#[bench::swarm(FamilyWorkload::new("swarm"))]
#[bench::convoke(FamilyWorkload::new("convoke"))]
#[bench::lent_abilities(FamilyWorkload::new("lent-abilities"))]
#[bench::grants(FamilyWorkload::new("grants"))]
#[bench::blank(FamilyWorkload::new("blank"))]
#[bench::attachments(FamilyWorkload::new("attachments"))]
#[bench::layers(FamilyWorkload::new("layers"))]
#[bench::replacement(FamilyWorkload::new("replacement"))]
#[bench::costs(FamilyWorkload::new("costs"))]
#[bench::zones_and_text(FamilyWorkload::new("zones-and-text"))]
#[bench::copies(FamilyWorkload::new("copies"))]
#[bench::identity(FamilyWorkload::new("identity"))]
#[bench::two_faced(FamilyWorkload::new("two-faced"))]
#[bench::levels(FamilyWorkload::new("levels"))]
#[bench::face_down(FamilyWorkload::new("face-down"))]
#[bench::outside(FamilyWorkload::new("outside"))]
#[bench::turn_structure(FamilyWorkload::new("turn-structure"))]
#[bench::restart(FamilyWorkload::new("restart"))]
#[bench::cast_in_resolution(FamilyWorkload::new("cast-in-resolution"))]
#[bench::combat_assignment(FamilyWorkload::new("combat-assignment"))]
#[bench::combat_requirements(FamilyWorkload::new("combat-requirements"))]
#[bench::mana_changes(FamilyWorkload::new("mana-changes"))]
#[bench::reveals(FamilyWorkload::new("reveals"))]
#[bench::modes(FamilyWorkload::new("modes"))]
#[bench::player_states(FamilyWorkload::new("player-states"))]
#[bench::amass(FamilyWorkload::new("amass"))]
#[bench::sagas_and_classes(FamilyWorkload::new("sagas-and-classes"))]
#[bench::equipment_and_vehicles(FamilyWorkload::new("equipment-and-vehicles"))]
#[bench::colorless(FamilyWorkload::new("colorless"))]
#[bench::fast_mana(FamilyWorkload::new("fast-mana"))]
#[bench::piles(FamilyWorkload::new("piles"))]
#[bench::opening_hand(FamilyWorkload::new("opening-hand"))]
#[bench::player_designations(FamilyWorkload::new("player-designations"))]
#[bench::put_into_play(FamilyWorkload::new("put-into-play"))]
#[bench::artifact_engines(FamilyWorkload::new("artifact-engines"))]
#[bench::tempo_threats(FamilyWorkload::new("tempo-threats"))]
fn present(w: FamilyWorkload) -> u64 {
    black_box(measure(&w, TransitionSide::Present))
}

#[cfg(target_os = "linux")]
#[library_benchmark]
#[bench::exile_casts(FamilyWorkload::new("exile-casts"))]
#[bench::evoke(FamilyWorkload::new("evoke"))]
#[bench::graveyard_picks(FamilyWorkload::new("graveyard-picks"))]
#[bench::hand_attack(FamilyWorkload::new("hand-attack"))]
#[bench::mana_choices(FamilyWorkload::new("mana-choices"))]
#[bench::library_moves(FamilyWorkload::new("library-moves"))]
#[bench::surveil(FamilyWorkload::new("surveil"))]
#[bench::priced_mana(FamilyWorkload::new("priced-mana"))]
#[bench::doubling(FamilyWorkload::new("doubling"))]
#[bench::swarm(FamilyWorkload::new("swarm"))]
#[bench::convoke(FamilyWorkload::new("convoke"))]
#[bench::lent_abilities(FamilyWorkload::new("lent-abilities"))]
#[bench::grants(FamilyWorkload::new("grants"))]
#[bench::blank(FamilyWorkload::new("blank"))]
#[bench::attachments(FamilyWorkload::new("attachments"))]
#[bench::layers(FamilyWorkload::new("layers"))]
#[bench::replacement(FamilyWorkload::new("replacement"))]
#[bench::costs(FamilyWorkload::new("costs"))]
#[bench::zones_and_text(FamilyWorkload::new("zones-and-text"))]
#[bench::copies(FamilyWorkload::new("copies"))]
#[bench::identity(FamilyWorkload::new("identity"))]
#[bench::two_faced(FamilyWorkload::new("two-faced"))]
#[bench::levels(FamilyWorkload::new("levels"))]
#[bench::face_down(FamilyWorkload::new("face-down"))]
#[bench::outside(FamilyWorkload::new("outside"))]
#[bench::turn_structure(FamilyWorkload::new("turn-structure"))]
#[bench::restart(FamilyWorkload::new("restart"))]
#[bench::cast_in_resolution(FamilyWorkload::new("cast-in-resolution"))]
#[bench::combat_assignment(FamilyWorkload::new("combat-assignment"))]
#[bench::combat_requirements(FamilyWorkload::new("combat-requirements"))]
#[bench::mana_changes(FamilyWorkload::new("mana-changes"))]
#[bench::reveals(FamilyWorkload::new("reveals"))]
#[bench::modes(FamilyWorkload::new("modes"))]
#[bench::player_states(FamilyWorkload::new("player-states"))]
#[bench::amass(FamilyWorkload::new("amass"))]
#[bench::sagas_and_classes(FamilyWorkload::new("sagas-and-classes"))]
#[bench::equipment_and_vehicles(FamilyWorkload::new("equipment-and-vehicles"))]
#[bench::colorless(FamilyWorkload::new("colorless"))]
#[bench::fast_mana(FamilyWorkload::new("fast-mana"))]
#[bench::piles(FamilyWorkload::new("piles"))]
#[bench::opening_hand(FamilyWorkload::new("opening-hand"))]
#[bench::player_designations(FamilyWorkload::new("player-designations"))]
#[bench::put_into_play(FamilyWorkload::new("put-into-play"))]
#[bench::artifact_engines(FamilyWorkload::new("artifact-engines"))]
#[bench::tempo_threats(FamilyWorkload::new("tempo-threats"))]
fn control(w: FamilyWorkload) -> u64 {
    black_box(measure(&w, TransitionSide::Control))
}

#[cfg(target_os = "linux")]
library_benchmark_group!(
    name = present_cost,
    config = LibraryBenchmarkConfig::default()
        .tool(Callgrind::with_args(["collect-atstart=no"]).entry_point(EntryPoint::None)),
    benchmarks = [present, control]
);

#[cfg(target_os = "linux")]
main!(library_benchmark_groups = present_cost);

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("family_counts: Gungraun needs Valgrind, on Linux; run `just count-gate --family`");
}
