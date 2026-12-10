//! Declaration matching and combat candidate helpers for the combat planner (`combat.rs`).

use vellum_engine::card::Keywords;
use vellum_engine::layout::Queue as _;
use vellum_engine::state::CombatRole;
use vellum_engine::{Candidates, Choice, Decision, Layout, Opt, Seat, State};

use super::{Aim, Declare};

/// The choice that makes declaration `want` at decision `d`: its creature, or one
/// interchangeable with it; for [`Declare::Every`], any attacker with power. `None` when it
/// is no longer legal.
pub(super) fn declare<L: Layout>(
    s: &State<L>,
    d: &Decision<L>,
    want: Declare<L>,
) -> Option<Choice> {
    let Candidates::Options(options) = &d.candidates else {
        return None;
    };
    let pos = match want {
        Declare::AttackAll(a, _) => options
            .iter()
            .position(|&o| matches!(o, Opt::AttackAll(b) if like(s, a, b)))
            .or_else(|| {
                options.iter().position(
                    |&o| matches!(o, Opt::Attack { slot: b, band: None } if like(s, a, b)),
                )
            }),
        Declare::Every(_) => options
            .iter()
            .position(|&o| {
                matches!(
                    o,
                    Opt::AttackAll(b)
                        if s.multiplicity(b) > 1
                            && { s.derived(b).power } > <L::Pt as vellum_engine::Number>::ZERO
                )
            })
            .or_else(|| {
                options.iter().position(|&o| {
                    matches!(
                        o,
                        Opt::Attack {
                            slot: b,
                            band: None,
                        } if { s.derived(b).power } > <L::Pt as vellum_engine::Number>::ZERO
                    )
                })
            }),
        _ => options.iter().position(|&o| match (want, o) {
            (
                Declare::Attack(a, _),
                Opt::Attack {
                    slot: b,
                    band: None,
                },
            )
            | (Declare::Block(a, _), Opt::Block(b)) => like(s, a, b),
            (
                Declare::Band {
                    slot: a, first: f, ..
                },
                Opt::Attack {
                    slot: b,
                    band: Some(g),
                },
            ) => {
                like(s, a, b)
                    && ((a == f && b == g)
                        || (a != f && (f == g || s.definition(f).key() == s.definition(g).key())))
            }
            _ => false,
        }),
    };
    pos.map(|i| Choice(i as u16))
}

/// The answer to the question that follows declaring `d`: what it attacks or blocks.
pub(super) fn follow_up<L: Layout>(d: Declare<L>) -> Opt<L> {
    match d {
        Declare::Attack(_, target)
        | Declare::AttackAll(_, target)
        | Declare::Band { target, .. }
        | Declare::Every(target) => match target {
            // [`option`] reads this as the one defending player of a game of two.
            Aim::Player(p) => Opt::AttackPlayer(p),
            Aim::Walker(w) => Opt::Defender(Some(w)),
        },
        Declare::Block(_, a) => Opt::Object(a),
    }
}

/// Every creature of ours a decision's options could declare: the ones it names, and those
/// interchangeable with one, which the engine offers as the same option (§7.2).
pub(super) fn offered<L: Layout>(
    s: &State<L>,
    d: &Decision<L>,
    pick: impl Fn(Opt<L>) -> Option<L::Slot>,
) -> Vec<L::Slot> {
    let Candidates::Options(options) = &d.candidates else {
        return Vec::new();
    };
    let named: Vec<L::Slot> = options.iter().filter_map(|&o| pick(o)).collect();
    s.battlefield()
        .iter()
        .copied()
        .filter(|&c| named.iter().any(|&n| like(s, n, c)))
        .filter(|&c| matches!(s.object(c).combat(), CombatRole::None))
        .collect()
}

/// Whether two creatures are interchangeable: the same card, the same power and toughness.
fn like<L: Layout>(s: &State<L>, a: L::Slot, b: L::Slot) -> bool {
    a == b
        || (s.controller(a) == s.controller(b)
            && s.definition(a).key() == s.definition(b).key()
            && { s.derived(a).power } == { s.derived(b).power }
            && { s.derived(a).toughness } == { s.derived(b).toughness }
            && s.object(a).is_tapped() == s.object(b).is_tapped())
}

/// Whether `blocker` could block `attacker`, by evasion
/// ([CR 702.9b](https://yawgatog.com/resources/magic-rules/#R7029b)): "A creature with
/// flying can't be blocked except by creatures with flying and/or reach."
pub(super) fn can_block<L: Layout>(s: &State<L>, blocker: L::Slot, attacker: L::Slot) -> bool {
    let has = |slot: L::Slot, k: Keywords| s.derived(slot).keywords.intersects(k);
    !has(attacker, Keywords::FLYING) || has(blocker, Keywords::FLYING.union(Keywords::REACH))
}

/// The opponents' creatures attacking `me` or a planeswalker of `me`'s, the only ones `me`
/// may block (see CR 802.4a). An attacker whose planeswalker left combat attacks nobody and
/// still counts.
pub(super) fn attacking<L: Layout>(s: &State<L>, me: Seat) -> Vec<L::Slot> {
    s.battlefield()
        .iter()
        .copied()
        .filter(|&a| {
            s.controller(a) != me
                && s.object(a).is_attacking()
                && s.defending_player(a).is_none_or(|p| p == me)
        })
        .collect()
}

/// The choice naming `want` among a decision's candidates. [`Opt::AttackPlayer`] names
/// [`Opt::Defender`]`(None)` too, the one defending player of a game of two.
pub(super) fn option<L: Layout>(d: &Decision<L>, want: Opt<L>) -> Option<Choice> {
    match &d.candidates {
        Candidates::Options(_) | Candidates::Catalog(_) | Candidates::NumberRange(_) => {
            d.candidates.options().position(|o| {
                o == want || (o == Opt::Defender(None) && matches!(want, Opt::AttackPlayer(_)))
            })
        }
        Candidates::Objects(_) => match want {
            Opt::Object(slot) => d.object_candidates().position(|s| s == slot),
            _ => None,
        },
    }
    .map(|i| Choice(i as u16))
}
