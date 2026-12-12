use super::generate::{Job, file};
use super::*;

/// The corpus as committed, each file recorded as read so Ignite reruns these tests when one
/// changes.
fn corpus() -> Vec<Set> {
    let dir = Path::new("engine/crates/vellum_bench/corpus");
    for p in (0..PAIRINGS.len()).map(Some).chain([None]) {
        let relative = path(dir, p);
        vellum_test_files::read(&relative)
            .unwrap_or_else(|e| panic!("{}: {e}", relative.display()));
    }
    load(&corpus_dir()).unwrap()
}

/// FNV-1a, folding `bytes` into `h`.
fn fold(h: u64, bytes: &[u8]) -> u64 {
    bytes
        .iter()
        .fold(h, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

const FNV: u64 = 0xcbf2_9ce4_8422_2325;

/// The corpus is the champion benchmark's input: if a file or the decision a position
/// reaches changed, every saved count would silently measure something else. A change to the
/// engine, the cards or the rollout policy that moves a reached state updates this pin on
/// purpose, and the trend's earlier counts are void.
#[test]
fn corpus_never_changes() {
    let mut files = FNV;
    let mut states = FNV;
    for set in corpus() {
        files = fold(files, to_text(&set.file).unwrap().as_bytes());
        for position in &set.file.positions {
            let reached = reach(&set.table, position).unwrap();
            states = fold(states, &reached.canonical_hash().to_le_bytes());
        }
    }
    assert_eq!(
        (files, states),
        (0x0c4e_123b_158b_c624, 0x23ab_8558_4c77_30d8)
    );
}

/// Each position stops at a decision of its kind with a real choice, in the seat its kind
/// names: a turn in deck `i`'s seat, a reply in the other.
#[test]
fn every_position_reaches_its_kind() {
    let sets = corpus();
    let positions: usize = sets.iter().map(|s| s.file.positions.len()).sum();
    assert_eq!(positions, 80);
    for set in &sets {
        for (k, position) in set.file.positions.iter().enumerate() {
            assert_eq!(position.kind, Kind::BOTH[k % 2], "{:?}", set.file.decks);
            assert!(position.turn >= FIRST_TURN);
            let active = Seat::try_new(position.board.active).unwrap();
            if let Some(p) = set.pairing {
                assert_eq!(active, first_deck_seat(p), "{}", file_name(p));
            }
            let reached = reach(&set.table, position).unwrap();
            assert!(reached.candidates() >= 2);
            let expected = match position.kind {
                Kind::Turn => active,
                Kind::Reply => other(active),
            };
            assert_eq!(
                reached.seat(),
                expected,
                "{:?} {position:?}",
                set.file.decks
            );
        }
    }
}

/// Two pairings regenerated into a temporary directory are byte for byte the committed files.
#[test]
#[ignore = "plays the champion's games: minutes of CPU"]
fn the_generator_is_deterministic() {
    let dir = std::env::temp_dir().join(format!("lucca-corpus-{}", std::process::id()));
    for p in [0, 9] {
        let out = path(&dir, Some(p));
        std::fs::create_dir_all(out.parent().unwrap()).unwrap();
        std::fs::write(&out, to_text(&file(Job::Pairing(p)).unwrap()).unwrap()).unwrap();
        let committed = vellum_test_files::read(path(
            Path::new("engine/crates/vellum_bench/corpus"),
            Some(p),
        ))
        .unwrap();
        assert!(
            std::fs::read(&out).unwrap() == committed,
            "{}",
            file_name(p)
        );
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Every benchmarked decision chooses as it always has and spends the same steps: the
/// champion's moves must not change under a speedup, and a count only compares with another of
/// the same work. A change that moves a decision on purpose updates this pin, and the trend's earlier counts are void.
#[test]
fn decisions_never_change() {
    corpus();
    let mut h = FNV;
    let mut steps = 0;
    for w in Workload::all() {
        for m in measure_set(&w, WORK, 1, Some(MINIATURE), &mut || {}) {
            h = fold(h, serde_json::to_string(&m.chosen).unwrap().as_bytes());
            h = fold(h, &m.work.to_le_bytes());
            steps += m.work;
        }
    }
    assert_eq!((h, steps), (6_262_489_937_682_575_263, 52_616));
}

/// Games with Eldrazi Spawn tokens and Eldrazi Temple, played by the rollout policy with every
/// reference check at every decision, agree with the references: stacks of Spawn tokens, which
/// the sequence reference once counted as one permanent and the payment's rich path as one
/// source, and an Eldrazi Temple under Yavimaya, Cradle of Growth, whose restricted {C}{C} the
/// prefilter once counted as one mana, and an Ancient Tomb under Yavimaya, whose {C}{C} the
/// payment once made where its plan expected one {C}. Each pair is a pairing and a seed that
/// reached one of those boards.
#[test]
fn eldrazi_games_agree_with_the_references() {
    use vellum_engine::{Profile, check_references};
    for (p, seed) in [(22, 0), (26, 2), (27, 0), (27, 5), (28, 2)] {
        let t = table(p);
        let policy = RolloutPolicy::new(&t);
        let mut s = State::<Large>::deal(&t, seed, Profile::SMART).unwrap();
        let mut x = Scratch::<Large>::new();
        let mut rng = SplitMix64::new(seed);
        while let Step::Decide(d) = next(&mut s, &t, &mut x, &mut Replay) {
            if let Err(v) = check_references(&s, &t) {
                panic!("pairing {p} seed {seed} turn {}: {v:?}", s.turn().number());
            }
            let mut soft = Softmax {
                rng: &mut rng,
                temperature: ROLLOUT_TEMPERATURE,
            };
            let c = policy.choose_soft(&t, Observation::new(&s, d.decider), &d, &mut soft);
            apply(&mut s, &t, &mut x, &mut Replay, c);
        }
    }
}

/// The corpus's pairings are made of `DECKS`, which is fixed so that the committed corpus stays
/// the champion benchmark's input. It equals the test deck list while that list has these eight
/// decks. Adding a deck to `TEST_DECKS` fails this test on purpose: the deck joins `DECKS`, the
/// corpus is regenerated with it, and every verifier records a new bar, which a changed pool
/// allows (rule 6 of `count-gate.toml`).
#[test]
fn the_pairings_decks_are_the_test_decks() {
    assert_eq!(DECKS.as_slice(), vellum_cards::decks::TEST_DECKS);
}

/// The other seat of a pairing's two.
fn other(seat: Seat) -> Seat {
    match seat {
        Seat::P0 => Seat::P1,
        Seat::P1 => Seat::P0,
        Seat::P2 | Seat::P3 | Seat::P4 | Seat::P5 => panic!("two-player only"),
    }
}
