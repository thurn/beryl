//! Seeded differential tests of combat requirements and restrictions against the independent
//! enumerating reference (`crate::facade::reference::verify_all_paths`), plus banding interaction.

use super::{Game, options, stop_at};
use crate::facade::card::{Ability, CardDef, Face, Keywords, Objects, Players, RuleChange, Types};
use crate::facade::combat;
use crate::facade::reference::verify_all_paths;
use crate::facade::state::Pending;
use crate::facade::{
    Candidates, CardTable, Choice, DecisionKind, Decklist, GameTable, Opt, Replay, Step, TurnStep,
    apply, next,
};
use vellum_card::{Filter, Governed, When};
use vellum_kernel::format::Format;

macro_rules! rule_card {
    ($ident:ident, $name:literal, $keywords:expr, $abilities:expr) => {
        static $ident: CardDef = CardDef {
            name: $name,
            shape: vellum_card::definition::Shape::Single,
            faces: &[Face {
                types: Types::CREATURE,
                power: Some(2),
                toughness: Some(2),
                keywords: $keywords,
                abilities: $abilities,
                has_mana_cost: true,
                ..Face::EMPTY
            }],
            tokens: &[],
        };
    };
}

static MUST_BLOCK: RuleChange = RuleChange {
    players: Players::You,
    what: Governed::MustBlock(Objects::This),
    when: When::AsUsual,
};
static MUST_BE_BLOCKED: RuleChange = RuleChange {
    players: Players::You,
    what: Governed::MustBeBlocked(Objects::This),
    when: When::AsUsual,
};
static NEEDS_THREE_BLOCKERS: RuleChange = RuleChange {
    players: Players::You,
    what: Governed::BlockedByAtLeast {
        attackers: Objects::This,
        blockers: 3,
    },
    when: When::AsUsual,
};
static BLOCKS_FLIERS: RuleChange = RuleChange {
    players: Players::You,
    what: Governed::BlocksOnly {
        blockers: Objects::This,
        attackers: &Filter::Keywords(Keywords::FLYING),
    },
    when: When::AsUsual,
};
static MUST_ATTACK: RuleChange = RuleChange {
    players: Players::You,
    what: Governed::MustAttack(Objects::This),
    when: When::AsUsual,
};
static ALONE_BOTH: RuleChange = RuleChange {
    players: Players::You,
    what: Governed::Alone {
        attack: true,
        block: true,
        creatures: Objects::This,
    },
    when: When::AsUsual,
};
static LIMIT_ONE_ATTACKER: RuleChange = RuleChange {
    players: Players::EachPlayer,
    what: Governed::CombatLimit {
        attackers: Some(1),
        blockers: None,
    },
    when: When::AsUsual,
};
static LIMIT_ONE_BLOCKER: RuleChange = RuleChange {
    players: Players::EachPlayer,
    what: Governed::CombatLimit {
        attackers: None,
        blockers: Some(1),
    },
    when: When::AsUsual,
};
static LIMIT_TWO_BLOCKERS: RuleChange = RuleChange {
    players: Players::EachPlayer,
    what: Governed::CombatLimit {
        attackers: None,
        blockers: Some(2),
    },
    when: When::AsUsual,
};
static BLOCK_ANY: RuleChange = RuleChange {
    players: Players::You,
    what: Governed::BlockAnyNumber(Objects::This),
    when: When::AsUsual,
};
static CANT_BLOCK_RULE: RuleChange = RuleChange {
    players: Players::You,
    what: Governed::Block(Objects::This),
    when: When::Never,
};
static CANT_ATTACK_RULE: RuleChange = RuleChange {
    players: Players::You,
    what: Governed::Attack {
        attackers: Objects::This,
        unless_defender_controls: None,
    },
    when: When::Never,
};

rule_card!(VANILLA, "Vanilla", Keywords::NONE, &[]);
rule_card!(
    THREE,
    "Three",
    Keywords::MENACE,
    &[Ability::rule_change(&NEEDS_THREE_BLOCKERS)]
);
rule_card!(
    THREE_PREY,
    "ThreePrey",
    Keywords::NONE,
    &[
        Ability::rule_change(&NEEDS_THREE_BLOCKERS),
        Ability::rule_change(&MUST_BE_BLOCKED),
    ]
);
rule_card!(
    FLIER_GUARD,
    "FlierGuard",
    Keywords::REACH,
    &[Ability::rule_change(&BLOCKS_FLIERS)]
);
rule_card!(FLIER, "Flier", Keywords::FLYING, &[]);
rule_card!(REACH, "Reach", Keywords::REACH, &[]);
rule_card!(MENACE, "Menace", Keywords::MENACE, &[]);
rule_card!(
    LURED,
    "Lured",
    Keywords::NONE,
    &[Ability::rule_change(&MUST_BLOCK)]
);
rule_card!(
    LURED_FLIER,
    "LuredFlier",
    Keywords::FLYING,
    &[Ability::rule_change(&MUST_BLOCK)]
);
rule_card!(
    LURED_MENACE,
    "LuredMenace",
    Keywords::MENACE,
    &[Ability::rule_change(&MUST_BLOCK)]
);
rule_card!(
    PREY,
    "Prey",
    Keywords::NONE,
    &[Ability::rule_change(&MUST_BE_BLOCKED)]
);
rule_card!(
    PREY_MENACE,
    "PreyMenace",
    Keywords::MENACE,
    &[Ability::rule_change(&MUST_BE_BLOCKED)]
);
rule_card!(
    RECKLESS,
    "Reckless",
    Keywords::NONE,
    &[Ability::rule_change(&MUST_ATTACK)]
);
rule_card!(
    SHY,
    "Shy",
    Keywords::NONE,
    &[Ability::rule_change(&ALONE_BOTH)]
);
rule_card!(
    SHY_RECKLESS,
    "ShyReckless",
    Keywords::NONE,
    &[
        Ability::rule_change(&ALONE_BOTH),
        Ability::rule_change(&MUST_ATTACK),
    ]
);
rule_card!(
    SHY_FLIER,
    "ShyFlier",
    Keywords::FLYING,
    &[Ability::rule_change(&ALONE_BOTH)]
);
rule_card!(
    GUARD,
    "Guard",
    Keywords::NONE,
    &[Ability::rule_change(&BLOCK_ANY)]
);
rule_card!(
    NO_BLOCK,
    "NoBlock",
    Keywords::NONE,
    &[Ability::rule_change(&CANT_BLOCK_RULE)]
);
rule_card!(
    NO_ATTACK,
    "NoAttack",
    Keywords::NONE,
    &[Ability::rule_change(&CANT_ATTACK_RULE)]
);
rule_card!(BANDER, "Bander", Keywords::BANDING, &[]);

static ARBITER_ATK: CardDef = CardDef {
    name: "ArbiterAtk",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::ARTIFACT,
        abilities: &[Ability::rule_change(&LIMIT_ONE_ATTACKER)],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};
static ARBITER_BLK1: CardDef = CardDef {
    name: "ArbiterBlk1",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::ARTIFACT,
        abilities: &[Ability::rule_change(&LIMIT_ONE_BLOCKER)],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};
static ARBITER_BLK2: CardDef = CardDef {
    name: "ArbiterBlk2",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::ARTIFACT,
        abilities: &[Ability::rule_change(&LIMIT_TWO_BLOCKERS)],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

const POOL: &[&CardDef] = &[
    &VANILLA,
    &THREE,
    &THREE_PREY,
    &FLIER_GUARD,
    &FLIER,
    &REACH,
    &MENACE,
    &LURED,
    &LURED_FLIER,
    &LURED_MENACE,
    &PREY,
    &PREY_MENACE,
    &RECKLESS,
    &SHY,
    &SHY_RECKLESS,
    &SHY_FLIER,
    &GUARD,
    &NO_BLOCK,
    &NO_ATTACK,
    &BANDER,
    &ARBITER_ATK,
    &ARBITER_BLK1,
    &ARBITER_BLK2,
];

const CREATURES: &[&str] = &[
    "Vanilla",
    "Flier",
    "Reach",
    "Menace",
    "Lured",
    "LuredFlier",
    "LuredMenace",
    "Prey",
    "PreyMenace",
    "Reckless",
    "Shy",
    "ShyReckless",
    "ShyFlier",
    "Guard",
    "NoBlock",
    "NoAttack",
];

fn next_rng(rng: &mut u64) -> u64 {
    *rng ^= *rng << 13;
    *rng ^= *rng >> 7;
    *rng ^= *rng << 17;
    *rng
}

static CARDS: CardTable = CardTable::new(POOL);

/// Puts one to four random creatures on each side of `g`, and an Arbiter on one board in
/// eight, drawing from `rng`.
fn put_seeded_board(g: &mut Game, rng: &mut u64) {
    let active = g.attacker;
    let defender = g.defender();
    let n_atk = 1 + (next_rng(rng) % 4) as usize;
    let n_def = 1 + (next_rng(rng) % 4) as usize;

    let mut atk_counts = [0u8; 16];
    for _ in 0..n_atk {
        let mut idx = (next_rng(rng) as usize) % CREATURES.len();
        while atk_counts[idx] >= 3 {
            idx = (idx + 1) % CREATURES.len();
        }
        atk_counts[idx] += 1;
        g.put(active, CREATURES[idx]);
    }
    let mut guards = 0usize;
    let mut def_counts = [0u8; 16];
    for _ in 0..n_def {
        let mut idx = (next_rng(rng) as usize) % CREATURES.len();
        // Keep at most 2 `Guard`s so brute-force enumeration stays fast.
        if CREATURES[idx] == "Guard" {
            if guards >= 2 {
                idx = 0;
            } else {
                guards += 1;
            }
        }
        while def_counts[idx] >= 3 {
            idx = (idx + 1) % CREATURES.len();
        }
        def_counts[idx] += 1;
        g.put(defender, CREATURES[idx]);
    }
    // Each Arbiter joins one board in eight, and no board has two.
    let arbiters = [
        (active, "ArbiterAtk"),
        (defender, "ArbiterBlk1"),
        (defender, "ArbiterBlk2"),
    ];
    if let Some(&(seat, name)) = arbiters.get((next_rng(rng) % 8) as usize) {
        g.put(seat, name);
    }
}

#[test]
fn requirements_match_enumerating_reference_on_300_seeded_boards() {
    let mut deck: Vec<(u8, &str)> = CREATURES.iter().map(|&name| (3, name)).collect();
    deck.push((1, "ArbiterAtk"));
    deck.push((1, "ArbiterBlk1"));
    deck.push((1, "ArbiterBlk2"));
    let t = GameTable::new(
        Format::CONSTRUCTED,
        &CARDS,
        [deck.as_slice(), deck.as_slice()],
    )
    .expect("requirements test table");

    // How many attack and block declarations the reference checked: a board that never
    // reaches a declaration checks nothing, so the counts are asserted below.
    let (mut attacks, mut blocks) = (0u32, 0u32);
    for seed in 0..300u64 {
        let mut rng = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15).wrapping_add(1);
        let mut g = Game::with_table(t.clone(), seed);
        put_seeded_board(&mut g, &mut rng);

        // Advance to DeclareAttackers.
        loop {
            match next(&mut g.s, &g.t, &mut g.x, &mut Replay) {
                Step::Decide(d) if d.kind == DecisionKind::Priority => {
                    apply(&mut g.s, &g.t, &mut g.x, &mut Replay, Choice(0));
                }
                Step::Decide(d) if d.kind == DecisionKind::Attacker => {
                    verify_all_paths(&g.s, &g.t);
                    attacks += 1;
                    break;
                }
                Step::Decide(_) | Step::Over(_) => break,
            }
        }

        // Pick a random legal attack declaration so we can test DeclareBlockers too.
        loop {
            match next(&mut g.s, &g.t, &mut g.x, &mut Replay) {
                Step::Decide(d) if d.kind == DecisionKind::Attacker => {
                    let Candidates::Options(ref opts) = d.candidates else {
                        break;
                    };
                    let slice = opts.as_slice();
                    // Prefer attacking if possible so DeclareBlockers is reached.
                    let non_done: Vec<usize> = slice
                        .iter()
                        .enumerate()
                        .filter(|&(_, &o)| o != Opt::Done)
                        .map(|(i, _)| i)
                        .collect();
                    let pick = if !non_done.is_empty() && !next_rng(&mut rng).is_multiple_of(3) {
                        non_done[(next_rng(&mut rng) as usize) % non_done.len()]
                    } else {
                        (next_rng(&mut rng) as usize) % slice.len()
                    };
                    apply(&mut g.s, &g.t, &mut g.x, &mut Replay, Choice(pick as u16));
                }
                Step::Decide(d) if d.kind == DecisionKind::Priority => {
                    apply(&mut g.s, &g.t, &mut g.x, &mut Replay, Choice(0));
                }
                Step::Decide(d) if d.kind == DecisionKind::Blocker => {
                    verify_all_paths(&g.s, &g.t);
                    blocks += 1;
                    break;
                }
                Step::Decide(_) | Step::Over(_) => break,
            }
        }
    }
    assert!(
        attacks >= 250 && blocks >= 200,
        "{attacks} attacks, {blocks} blocks"
    );
}

#[test]
fn banding_spread_block_does_not_satisfy_lure() {
    let deck: &Decklist = &[(4, "Bander"), (4, "Lured"), (12, "Vanilla")];
    let t = GameTable::new(Format::CONSTRUCTED, &CARDS, [deck, deck]).expect("banding+lure table");
    let mut g = Game::with_table(t, 1);
    let active = g.attacker;
    let defender = g.defender();

    let bander = g.put(active, "Bander");
    let lured = g.put(active, "Lured");
    let other_lured = g.put(active, "Lured");
    let blocker = g.put(defender, "Vanilla");

    // Advance to DeclareAttackers and attack as one band [bander, lured] plus other_lured alone.
    loop {
        match next(&mut g.s, &g.t, &mut g.x, &mut Replay) {
            Step::Decide(d) if d.kind == DecisionKind::Priority => {
                apply(&mut g.s, &g.t, &mut g.x, &mut Replay, Choice(0));
            }
            Step::Decide(d) if d.kind == DecisionKind::Attacker => {
                let Candidates::Options(opts) = d.candidates else {
                    panic!("expected options");
                };
                let slice = opts.as_slice();
                let start_band = Opt::Attack {
                    slot: bander,
                    band: Some(bander),
                };
                let join_band = Opt::Attack {
                    slot: lured,
                    band: Some(bander),
                };
                let pick = slice
                    .iter()
                    .position(|&o| o == start_band)
                    .or_else(|| slice.iter().position(|&o| o == join_band))
                    .or_else(|| slice.iter().position(|&o| o == Opt::attack(other_lured)))
                    .or_else(|| slice.iter().position(|&o| o == Opt::Done))
                    .expect("pick");
                let done = slice[pick] == Opt::Done;
                apply(&mut g.s, &g.t, &mut g.x, &mut Replay, Choice(pick as u16));
                if done {
                    break;
                }
            }
            Step::Decide(_) | Step::Over(_) => break,
        }
    }

    // Advance to DeclareBlockers: blocker is forced to block (only 1 blocker, no Done), so
    // the engine advances silently to BlockTarget where ONLY the two Lured creatures are offered,
    // NOT Bander (even though blocking Bander would later spread to Lured under CR 702.22h).
    loop {
        match next(&mut g.s, &g.t, &mut g.x, &mut Replay) {
            Step::Decide(d) if d.kind == DecisionKind::Priority => {
                apply(&mut g.s, &g.t, &mut g.x, &mut Replay, Choice(0));
            }
            Step::Decide(d) if d.kind == DecisionKind::BlockTarget => {
                let Candidates::Objects(targets) = d.candidates else {
                    panic!("expected objects");
                };
                assert_eq!(
                    targets.count(),
                    2,
                    "only the two Lured creatures should be offered, not Bander"
                );
                assert!(targets.contains(lured));
                assert!(targets.contains(other_lured));
                assert!(!targets.contains(bander));
                let _ = blocker;
                break;
            }
            Step::Decide(d) => panic!("unexpected decision before BlockTarget: {:?}", d.kind),
            Step::Over(o) => panic!("unexpected game over before BlockTarget: {o:?}"),
        }
    }
}

/// Stops after declaring the given attackers. Ask for blockers directly so the
/// test can inspect a declaration even when the engine would elide a forced pick.
fn ask_for_blocks(g: &mut Game, attackers: &[crate::facade::ids::Slot]) {
    g.pass_to_combat();
    for &attacker in attackers {
        g.pick(DecisionKind::Attacker, Opt::attack(attacker));
    }
    stop_at(g, TurnStep::DeclareAttackers);
    g.s.ask(Pending::DeclareBlockers {
        blocker: None,
        done: crate::facade::PlayerSet::default(),
    });
}

#[test]
fn three_blocker_minimum_applies_before_maximizing_requirements() {
    let deck: &Decklist = &[
        (1, "Three"),
        (1, "ThreePrey"),
        (1, "Guard"),
        (12, "Vanilla"),
    ];
    for (name, required) in [("Three", false), ("ThreePrey", true)] {
        for count in [2, 3] {
            let t = GameTable::new(Format::CONSTRUCTED, &CARDS, [deck, deck]).unwrap();
            let mut g = Game::with_table(t, 1);
            let attacker = g.put(g.attacker, name);
            g.put(g.defender(), "Guard");
            for _ in 1..count {
                g.put(g.defender(), "Vanilla");
            }
            ask_for_blocks(&mut g, &[attacker]);
            verify_all_paths(&g.s, &g.t);

            let first = options(&combat::block_decision(&g.s, &g.t, None).unwrap());
            if count == 2 {
                assert_eq!(first, [Opt::Done]);
                continue;
            }
            assert_eq!(first.contains(&Opt::Done), !required);
            for placed in 1..=count {
                let blocker = options(&combat::block_decision(&g.s, &g.t, None).unwrap())
                    .into_iter()
                    .find(|opt| matches!(opt, Opt::Block(_)))
                    .expect("a blocker that can complete the group of three");
                combat::choose_blocker(&mut g.s, &g.t, &mut g.x.events, blocker).unwrap();
                combat::block_attacker(&mut g.s, &g.t, attacker).unwrap();
                let picks = options(&combat::block_decision(&g.s, &g.t, None).unwrap());
                assert_eq!(picks.contains(&Opt::Done), placed == count);
            }
        }
    }
}

#[test]
fn the_one_allowed_blocker_can_choose_another_target_if_it_can_block_again() {
    let deck: &Decklist = &[
        (1, "ArbiterBlk1"),
        (1, "Guard"),
        (1, "Lured"),
        (1, "Reach"),
        (12, "Vanilla"),
    ];
    let t = GameTable::new(Format::CONSTRUCTED, &CARDS, [deck, deck]).unwrap();
    let mut g = Game::with_table(t, 1);
    let lured = g.put(g.attacker, "Lured");
    let plain = g.put(g.attacker, "Vanilla");
    let guard = g.put(g.defender(), "Guard");
    let reach = g.put(g.defender(), "Reach");
    g.put(g.defender(), "ArbiterBlk1");
    ask_for_blocks(&mut g, &[lured, plain]);
    verify_all_paths(&g.s, &g.t);

    for (blocker, can_block_plain) in [(guard, true), (reach, false)] {
        let aim = combat::block_decision(&g.s, &g.t, Some(blocker)).unwrap();
        let Candidates::Objects(targets) = aim.candidates else {
            panic!("expected block targets");
        };
        assert!(targets.contains(lured));
        assert_eq!(targets.contains(plain), can_block_plain);
    }
}

#[test]
fn a_blocker_restricted_to_fliers_cannot_block_a_ground_attacker() {
    let deck: &Decklist = &[(1, "FlierGuard"), (1, "Flier"), (12, "Vanilla")];
    let t = GameTable::new(Format::CONSTRUCTED, &CARDS, [deck, deck]).unwrap();
    let mut g = Game::with_table(t.clone(), 1);
    let ground = g.put(g.attacker, "Vanilla");
    g.put(g.defender(), "FlierGuard");
    ask_for_blocks(&mut g, &[ground]);
    verify_all_paths(&g.s, &g.t);
    let picks = options(&combat::block_decision(&g.s, &g.t, None).unwrap());
    assert_eq!(picks, [Opt::Done]);

    let mut g = Game::with_table(t, 1);
    let ground = g.put(g.attacker, "Vanilla");
    let flier = g.put(g.attacker, "Flier");
    let guard = g.put(g.defender(), "FlierGuard");
    ask_for_blocks(&mut g, &[ground, flier]);
    verify_all_paths(&g.s, &g.t);
    let picks = options(&combat::block_decision(&g.s, &g.t, None).unwrap());
    assert_eq!(picks, [Opt::Done, Opt::Block(guard)]);
    let aim = combat::block_decision(&g.s, &g.t, Some(guard)).unwrap();
    let Candidates::Objects(targets) = aim.candidates else {
        panic!("expected block targets");
    };
    assert_eq!(targets.count(), 1);
    assert!(targets.contains(flier));
}
