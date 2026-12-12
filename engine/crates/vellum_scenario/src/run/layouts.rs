//! Compare the engine's two state layouts as they play the same game.

use vellum_engine::{
    CardTable, Choice, Decision, GameTable, Large, Layout, Profile, Relayout, Replay, Scratch,
    State, Step, apply, next,
};

use super::snapshot::snapshot_from;
use super::{Runner, upcoming};
use crate::setup::{Slots, with_layout};
use crate::{Failure, Scenario};

/// Runs every action of a scenario, comparing the widened state and the decision with
/// those reached by playing the same choices in Large. A deal too big for Small plays
/// in Large alone, where the script and its assertions still have to pass.
pub fn plays_alike_in_both_layouts(
    cards: &'static CardTable,
    scenario: &Scenario,
) -> Result<(), Failure> {
    with_layout(
        cards,
        scenario,
        Slots::Dealt,
        scenario,
        |t, s, scenario| {
            let comparison = Box::new(LayoutComparison::new(&s, &t));
            let mut runner = Runner::from_position(t, s);
            runner.comparison = Some(comparison);
            play_actions(runner, scenario)
        },
        |t, s, scenario| play_actions(Runner::from_position(t, s), scenario),
    )
}

/// Plays a scenario in Large twice, once keeping identical tokens as token stacks and
/// identical spell copies as one batched stack entry, as every Large game does, and once making
/// each in a slot of its own, as the layout comparison does. Both games must pass the
/// scenario's assertions and end with the same final snapshot: the same life, zones, and
/// permanents by name, count and status, as a player sees them. Returns whether the batching
/// game held a token stack at any decision, so that a test can tell that it compared something.
pub fn plays_alike_with_batches(
    cards: &'static CardTable,
    scenario: &Scenario,
) -> Result<bool, Failure> {
    with_layout(
        cards,
        scenario,
        Slots::Dealt,
        scenario,
        |t, s, scenario| batches_alike(t, s.widen(), scenario),
        batches_alike,
    )
}

fn batches_alike(t: GameTable, s: State<Large>, scenario: &Scenario) -> Result<bool, Failure> {
    let single = t.without_batches();
    let mut stacked = false;
    let observe = |s: &State<Large>, _: &Step<Large>| stacked |= s.has_stacks();
    let batched = snapshot_from(
        Runner::from_position(t, s.clone()),
        scenario,
        false,
        observe,
    )?;
    let without = snapshot_from(Runner::from_position(single, s), scenario, false, |_, _| {})?;
    // `Assertion` has no `PartialEq`; its `Debug` text holds every field.
    let (batched, without) = (format!("{batched:?}"), format!("{without:?}"));
    if batched != without {
        return Err(Failure {
            scenario: scenario.name,
            action: None,
            message: format!(
                "the final snapshot differs with batches: {batched} \
                 without them: {without}"
            ),
        });
    }
    Ok(stacked)
}

fn play_actions<L: Layout>(mut runner: Runner<L>, scenario: &Scenario) -> Result<(), Failure> {
    let fail = |action, message| Failure {
        scenario: scenario.name,
        action,
        message,
    };
    runner.fix_rolls(scenario);
    for (i, &action) in scenario.actions.iter().enumerate() {
        runner.upcoming = upcoming(&scenario.actions[i..]);
        runner
            .act(action)
            .map_err(|message| fail(Some(i), message))?;
    }
    if let Some(comparison) = &runner.comparison {
        comparison
            .check_state(&runner.s)
            .map_err(|message| fail(scenario.actions.len().checked_sub(1), message))?;
    }
    Ok(())
}

/// A shadow game in Large, for tests that drive a Small game and compare the layouts at
/// each decision. The caller advances Small first and gives both games the same choices.
///
/// The shadow game makes each token and each spell copy in a slot of its own, as Small does
/// ([`GameTable::without_batches`]), rather than keeping identical tokens as one token stack
/// and identical copies as one batched stack entry: a stack of two Map tokens fills one slot
/// where Small fills two, so the states would differ slot by slot though they hold the same
/// permanents. Whether batching plays the same game is tested apart, by what a player can see
/// ([`plays_alike_with_batches`]).
pub struct LayoutComparison {
    table: GameTable,
    large: State<Large>,
    scratch: Scratch<Large>,
    decisions: usize,
}

impl LayoutComparison {
    /// Starts the shadow game from `small`, the game `table` plays.
    pub fn new(small: &State, table: &GameTable) -> Self {
        Self {
            table: table.without_batches(),
            large: small.widen(),
            scratch: Scratch::new(),
            decisions: 0,
        }
    }

    pub(super) fn set_profile(&mut self, profile: Profile) {
        self.large.set_profile(profile);
    }

    pub fn apply(&mut self, choice: Choice) {
        apply(
            &mut self.large,
            &self.table,
            &mut self.scratch,
            &mut Replay,
            choice,
        );
    }

    /// Advances Large and compares the resulting steps and states. A mismatch names the
    /// decision, its position in the game, and the first differing field.
    pub fn check_next<L: Layout>(
        &mut self,
        small: &State<L>,
        step: &Step<L>,
    ) -> Result<(), String> {
        let large = next(&mut self.large, &self.table, &mut self.scratch, &mut Replay);
        let widened = step.relayout();
        if widened != large {
            let difference = match (&widened, &large) {
                (Step::Decide(left), Step::Decide(right)) => {
                    format!("decision.{}", decision_difference(left, right))
                }
                (Step::Over(_), Step::Over(_)) => "outcome".to_string(),
                _ => "step".to_string(),
            };
            return Err(format!(
                "{} differs in {difference}: Small reached {widened:?}, Large reached {large:?}",
                self.position(small),
            ));
        }
        self.check_state(small)?;
        self.decisions += usize::from(matches!(step, Step::Decide(_)));
        Ok(())
    }

    fn check_state<L: Layout>(&self, small: &State<L>) -> Result<(), String> {
        if let Some(field) = small.relayout().first_difference(&self.large) {
            return Err(format!(
                "{} differs in state.{field} between Small and Large",
                self.position(small),
            ));
        }
        Ok(())
    }

    fn position<L: Layout>(&self, small: &State<L>) -> String {
        let turn = small.turn();
        format!(
            "decision {} in turn {} {:?}",
            self.decisions + 1,
            turn.number(),
            turn.step(),
        )
    }
}

fn decision_difference(left: &Decision<Large>, right: &Decision<Large>) -> &'static str {
    let Decision {
        player,
        decider,
        kind,
        candidates,
        prompt,
        about,
        filter,
    } = left;
    [
        (player != &right.player, "player"),
        (decider != &right.decider, "decider"),
        (kind != &right.kind, "kind"),
        (candidates != &right.candidates, "candidates"),
        (prompt != &right.prompt, "prompt"),
        (about != &right.about, "about"),
        (filter != &right.filter, "filter"),
    ]
    .into_iter()
    .find_map(|(differs, field)| differs.then_some(field))
    .expect("the decisions differ")
}

#[cfg(test)]
mod tests {
    use vellum_card::effect::build::{create_tokens, you};
    use vellum_engine::card::{Ability, CardDef, Face, Types};
    use vellum_engine::{
        CardTable, Format, GameTable, Profile, Replay, Scratch, Seat, State, TurnStep, Zone, next,
    };

    use super::{LayoutComparison, plays_alike_with_batches};
    use crate::prelude::{ME, advance_to};
    use crate::{Action, P0, P1, Scenario, plays_alike_in_both_layouts};

    static TOKEN: CardDef = vellum_card::card("Test Token", &[Face::EMPTY.types(Types::ARTIFACT)]);
    static SPELL: CardDef = vellum_card::card(
        "Make Two",
        &[Face::EMPTY
            .cost(vellum_card::ManaCost::NONE)
            .types(Types::SORCERY)
            .abilities(&[Ability::spell().effect(&create_tokens(you(), &TOKEN, 2))])],
    )
    .creating(&[&TOKEN]);
    static TOKEN_CARDS: CardTable = CardTable::new(&[&SPELL, &TOKEN]);

    /// P0 makes two tokens in turn 1 and two more in turn 3, then plays on to turn 5. Large
    /// keeps each pair as a token stack when it is made, and merges the two stacks into one
    /// at cleanup or in the untap step, where Small holds four tokens in four slots.
    const TOKENS_ACROSS_TURNS: Scenario = Scenario::new("token stacks across turns")
        .at(1, P0, TurnStep::PrecombatMain)
        .hand(P0, &["Make Two", "Make Two"])
        .library(P0, &["Make Two"; 4])
        .library(P1, &["Make Two"; 4])
        .actions(&[
            ME.casts("Make Two"),
            Action::Resolve,
            ME.has(Zone::Battlefield, "Test Token", 2),
            advance_to(3, TurnStep::PrecombatMain),
            ME.casts("Make Two"),
            Action::Resolve,
            ME.has(Zone::Battlefield, "Test Token", 4),
            advance_to(5, TurnStep::PrecombatMain),
            ME.has(Zone::Battlefield, "Test Token", 4),
        ]);

    #[test]
    fn a_game_whose_large_state_stacks_tokens_plays_alike_in_both_layouts() {
        plays_alike_in_both_layouts(&TOKEN_CARDS, &TOKENS_ACROSS_TURNS).unwrap();
    }

    #[test]
    fn token_stacks_end_where_single_tokens_do() {
        let stacked = plays_alike_with_batches(&TOKEN_CARDS, &TOKENS_ACROSS_TURNS).unwrap();
        assert!(stacked, "the Large game keeps its tokens as stacks");
    }

    #[test]
    fn a_layout_mismatch_names_the_first_decision_and_differing_state_field() {
        static CARDS: CardTable = CardTable::new(&[]);
        let table = GameTable::new(Format::CONSTRUCTED, &CARDS, [&[], &[]]).unwrap();
        let mut small = State::new(&table, 0, Profile::EXACT).unwrap();
        let mut comparison = LayoutComparison::new(&small, &table);
        small.board().set_life(Seat::P0, 12);
        let step = next(&mut small, &table, &mut Scratch::new(), &mut Replay);
        let failure = comparison.check_next(&small, &step).unwrap_err();
        assert!(failure.starts_with("decision 1 in turn"));
        assert!(failure.contains("state.players"));
    }
}
