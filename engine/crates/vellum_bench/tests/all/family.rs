use vellum_bench::family::{
    Family, FamilyWorkload, InTable, TransitionSide, control_table, roll_paired,
    roll_paired_with_measurement,
};
use vellum_cards::names;
use vellum_engine::state::CounterKind;
use vellum_engine::{
    Outcome, Profile, Scratch, Seat, StallReason, State, TurnStep, Zone, rederive,
};
use vellum_search::{RolloutPolicy, rollout};

static HYDRA: Family = Family {
    name: "hydra",
    swaps: &[(1, names::KALONIAN_HYDRA, names::OUST)],
    board_groups: &[],
};

#[test]
fn an_outgrown_family_rollout_pairs_the_full_large_replay() {
    let (table, in_table) = InTable::table(&HYDRA);
    let mut start = State::new(&table, 71, Profile::SMART).unwrap();
    start.board().begin_at(5, Seat::P0, TurnStep::PrecombatMain);
    let hydra = start
        .library(Seat::P0)
        .iter()
        .copied()
        .find(|&slot| start.definition_name(&table, slot) == names::KALONIAN_HYDRA)
        .unwrap();
    start.board().place(hydra, Zone::Battlefield).unwrap();
    start
        .board()
        .set_counters(hydra, CounterKind::PlusOne, 64)
        .unwrap();
    // The first attack doubles the Hydra's power to 128, and the second can win.
    start.board().set_life(Seat::P1, 200);
    rederive(&mut start, &table).unwrap();
    let w = FamilyWorkload {
        family: &HYDRA,
        policy: RolloutPolicy::new(&table),
        control_table: control_table(&table, &in_table),
        table,
        in_table,
        positions: vec![start],
        starts: vec![start],
    };

    let mut small = Scratch::unchecked();
    let mut large = Scratch::unchecked();
    let mut small_start = start;
    assert_eq!(
        rollout(&mut small_start, &w.table, &mut small, &w.policy),
        Outcome::Stalled(StallReason::Capacity)
    );
    assert_eq!(
        rollout(&mut start.widen(), &w.table, &mut large, &w.policy),
        Outcome::Win(Seat::P0)
    );
    assert!(small.counts.decisions > 0);

    let boundaries = [
        (TransitionSide::Control, true),
        (TransitionSide::Control, false),
        (TransitionSide::Present, true),
        (TransitionSide::Present, false),
    ];
    let mut measured = 0;
    let p = roll_paired_with_measurement(&w, |side, collecting| {
        assert_eq!((side, collecting), boundaries[measured % boundaries.len()]);
        measured += 1;
    });
    assert_eq!(p.large_rollouts, 1, "{p:?}");
    assert_eq!(p.capacity_stalls, 0, "{p:?}");
    assert_eq!(p.large_paired, p.paired, "{p:?}");
    assert_eq!(p.paired, large.counts.decisions, "{p:?}");
    assert_eq!(p.skipped, 0, "{p:?}");
    assert!(p.paired > small.counts.decisions, "{p:?}");
    assert_eq!(measured as u64, p.paired * 4);
    assert_eq!(roll_paired(&w), p);
}

/// A full corpus can still miss the mechanic if Mockingbird has nothing to copy or
/// Silkweaver Elite always enters with revolt off. Check coverage inside the counted steps.
#[cfg(debug_assertions)]
#[test]
fn paired_transitions_exercise_mana_spent_and_revolt() {
    use vellum_engine::{coverage, table::Capability};

    for (family, card, capability) in [
        ("mana-spent", names::MOCKINGBIRD, Capability::ManaSpent),
        (
            "revolt",
            names::SILKWEAVER_ELITE,
            Capability::LeftBattlefield,
        ),
    ] {
        let workload = FamilyWorkload::new(family);
        assert!(workload.table.can(capability), "{family}");
        assert!(!workload.control_table.can(capability), "{family}");
        let ability =
            coverage::address(&vellum_cards::CARDS.get(card).unwrap().front().abilities[0]);
        let mut exercised = 0;
        roll_paired_with_measurement(&workload, |side, collecting| {
            if collecting {
                coverage::start();
            } else if coverage::take().contains(&ability) {
                assert_eq!(side, TransitionSide::Present, "control exercised {card}");
                exercised += 1;
            }
        });
        assert!(exercised > 0, "no paired transition exercised {card}");
        eprintln!("{family}: {exercised} paired transitions exercised {card}");
    }
}
