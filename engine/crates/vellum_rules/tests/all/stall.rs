//! Fuzz loop detection: a test-only card whose `{0}: Untap this` ability loops forever, and
//! [`SameState`] failing when [`SAME_STATE_LIMIT`] consecutive decisions leave the state's
//! canonical hash unchanged.

use vellum_card::definition::card;
use vellum_card::prelude::{Ability, CardDef, Cost, Effect, Face, ManaCost, Objects, Types};
use vellum_kernel::layout::Layout;
use vellum_kernel::profile::Limits;
use vellum_kernel::repeats::{SAME_STATE_LIMIT, SameState};

use super::LAND;
use super::cast::Game;
use crate::facade::state::Zone;
use crate::facade::{
    CardTable, Choice, Decklist, GameTable, Opt, Outcome, Profile, Replay, Scratch, StallReason,
    State, Step, apply, next,
};

static SPINNER: CardDef = card(
    "Test Spinner",
    &[Face {
        types: Types::ARTIFACT,
        abilities: &[Ability::activated(Cost::mana(ManaCost::new(0, [0; 6])))
            .effect(&Effect::Untap(Objects::This))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

static CARDS: CardTable = CardTable::new(&[&SPINNER, &LAND]);
const DECK: &Decklist = &[(4, SPINNER.name), (36, LAND.name)];

/// Plays `s` with a deterministic agent that always takes the first non-pass option, checking
/// [`SameState`] at every decision.
fn play_first_non_pass<L: Layout>(
    seed: u64,
    t: &GameTable,
    s: &mut State<L>,
) -> Result<Outcome, String> {
    let mut x = Scratch::new();
    let mut same_state = SameState::default();
    loop {
        match next(s, t, &mut x, &mut Replay) {
            Step::Over(outcome) => return Ok(outcome),
            Step::Decide(d) => {
                if let Err(count) = same_state.observe(s.canonical_hash()) {
                    return Err(format!(
                        "seed {seed}: {count} consecutive decisions left the state unchanged"
                    ));
                }
                let choice = (0..d.len())
                    .find(|&i| !matches!(d.candidates.option(Choice(i as u16)), Some(Opt::Pass)))
                    .unwrap_or(0);
                apply(s, t, &mut x, &mut Replay, Choice(choice as u16));
            }
        }
    }
}

#[test]
fn looping_zero_cost_untap_card_stalls_on_decisions_per_turn() {
    let mut game = Game::with(&CARDS, DECK, Profile::EXACT);
    game.give(game.me, SPINNER.name, Zone::Battlefield);
    let mut large = game.s.widen();
    let result = play_first_non_pass(7, &game.t, &mut large);
    assert_eq!(result, Ok(Outcome::Stalled(StallReason::DecisionsPerTurn)));
}

#[test]
fn same_state_limit_fails_naming_seed_and_count() {
    let seed = 42_u64;
    let game = Game::with(&CARDS, DECK, Profile::EXACT);
    let hash = game.s.canonical_hash();
    let mut same_state = SameState::default();
    let mut failure = None;
    for _ in 0..=SAME_STATE_LIMIT {
        if let Err(count) = same_state.observe(hash) {
            failure = Some(format!(
                "seed {seed}: {count} consecutive decisions left the state unchanged"
            ));
            break;
        }
    }
    let message = failure.expect("expected SameState to fail at SAME_STATE_LIMIT");
    assert!(message.contains(&seed.to_string()), "{message}");
    assert!(message.contains(&SAME_STATE_LIMIT.to_string()), "{message}");
}

#[test]
fn looping_card_returns_to_the_same_priority_position() {
    let seed = 42_u64;
    let profile = Profile {
        limits: Limits::PLAYER,
        ..Profile::EXACT
    };
    let mut game = Game::with(&CARDS, DECK, profile);
    game.give(game.me, SPINNER.name, Zone::Battlefield);
    let mut state = game.s.widen();
    let mut scratch = Scratch::new();
    let mut guard = SameState::default();
    for _ in 0..10_000 {
        let Step::Decide(decision) = next(&mut state, &game.t, &mut scratch, &mut Replay) else {
            panic!("the looping card did not keep the game in play");
        };
        let activation = (0..decision.len()).find(|&i| {
            matches!(
                decision.candidates.option(Choice(i as u16)),
                Some(Opt::Activate { .. })
            )
        });
        if state.stack().is_empty()
            && activation.is_some()
            && let Err(count) = guard.observe(state.canonical_hash())
        {
            let message =
                format!("seed {seed}: {count} consecutive observations left the state unchanged");
            assert_eq!(
                message,
                "seed 42: 200 consecutive observations left the state unchanged"
            );
            return;
        }
        // Let the ability resolve before activating it again, so each observation is the
        // priority position with an empty stack rather than an ever-growing stack.
        let choice = if state.stack().is_empty() {
            activation.unwrap_or(0)
        } else {
            (0..decision.len())
                .find(|&i| {
                    matches!(
                        decision.candidates.option(Choice(i as u16)),
                        Some(Opt::Pass)
                    )
                })
                .unwrap_or(0)
        };
        apply(
            &mut state,
            &game.t,
            &mut scratch,
            &mut Replay,
            Choice(choice as u16),
        );
    }
    panic!("the looping card did not repeat a priority position often enough");
}
