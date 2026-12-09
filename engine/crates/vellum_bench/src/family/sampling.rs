use super::{
    Agent, AgentDecision, EVERY, GameTable, GreedyAgent, InTable, ObjectAbility, PER_GAME,
    POSITIONS, Profile, Replay, Scratch, State, Step, apply, hand, next, observe,
};
use vellum_engine::card::Types;

/// The first swap of the swarm workload is the landfall creature. Keep a position where its
/// controller has reached the six-land copy threshold.
fn has_six_lands(s: &State, t: &GameTable, family: &InTable) -> bool {
    let Some(card) = family.swarm else {
        return false;
    };
    let name = t.def(card).name;
    s.permanents_with_derived().any(|(slot, _)| {
        s.definition_name(t, slot) == name
            && s.permanents_with_derived()
                .filter(|&(land, _)| {
                    s.controller(land) == s.controller(slot)
                        && s.types(t, land).intersects(Types::LAND)
                })
                .count()
                >= 6
    })
}

/// Whether a permanent lists an ability lent by itself or by another permanent.
pub(super) fn has_lending(s: &State, t: &GameTable, self_lent: bool) -> bool {
    s.permanents_with_derived().any(|(slot, _)| {
        s.abilities(t, slot).any(|(ability, _)| {
            let ObjectAbility::Lent(row, _) = ability else {
                return false;
            };
            s.grant_rows()
                .get(usize::from(row))
                .and_then(|grant| grant.lender())
                .is_some_and(|lender| (lender == slot) == self_lent)
        })
    })
}

/// One game's positions: plays greedy agents with `family`'s deck under smart stops and keeps
/// the state at the first decision with a card of the family in play, then at the first
/// decision of every [`EVERY`]th turn after while one is, [`PER_GAME`] at most. The lending
/// family keeps only positions in which a permanent has an ability lent to it.
pub(super) fn cut(t: &GameTable, family: &InTable, seed: u64, out: &mut Vec<State>) {
    let mut s = State::new(t, seed, Profile::SMART).expect("decks that fit Small");
    let mut x = Scratch::new();
    let mut agents = [GreedyAgent::new(t), GreedyAgent::new(t)];
    let mut asked = [AgentDecision(0); 2];
    let (mut kept, mut next_turn) = (0, 0);
    while kept < PER_GAME {
        let Step::Decide(d) = next(&mut s, t, &mut x, &mut Replay) else {
            return;
        };
        let lending =
            !family.lent_abilities || has_lending(&s, t, true) || has_lending(&s, t, false);
        if s.turn().number() >= next_turn
            && lending
            && s.grant_rows().len() >= family.min_grants
            && if family.hand {
                hand::eligible(&s, t, family)
            } else if family.board_groups.is_empty() {
                family.in_play(&s)
            } else {
                s.permanents_with_derived().any(|(slot, _)| {
                    let controller = s.controller(slot);
                    family.board_groups.iter().all(|group| {
                        s.permanents_with_derived().any(|(other, _)| {
                            s.controller(other) == controller
                                && group.contains(&s.copiable(other).name(t))
                        })
                    })
                })
            }
        {
            out.push(s);
            kept += 1;
            next_turn = s.turn().number() + EVERY;
        }
        let i = d.decider.index();
        let c = agents[i].choose(observe(&s, t, &mut x, d.decider), &d, asked[i].take());
        apply(&mut s, t, &mut x, &mut Replay, c);
    }
}

/// Select a full corpus while retaining both types of lending when the games reach them.
pub(super) fn select(positions: &mut Vec<State>, table: &GameTable, in_table: &InTable) {
    if in_table.swarm.is_some() && positions.len() > POSITIONS {
        let late = positions
            .iter()
            .find(|s| has_six_lands(s, table, in_table))
            .copied();
        positions.truncate(POSITIONS);
        if !positions.iter().any(|s| has_six_lands(s, table, in_table))
            && let Some(s) = late
        {
            positions[0] = s;
        }
    } else if in_table.lent_abilities && positions.len() > POSITIONS {
        // Keep samples from across the games, including both a self-lending permanent
        // and a creature lent an ability by another permanent when the games reach them.
        let mut selected: Vec<_> = (0..POSITIONS)
            .map(|i| positions[i * (positions.len() - 1) / (POSITIONS - 1)])
            .collect();
        for (index, self_lent) in [true, false].into_iter().enumerate() {
            if !selected.iter().any(|s| has_lending(s, table, self_lent))
                && let Some(s) = positions.iter().find(|s| has_lending(s, table, self_lent))
            {
                selected[index] = *s;
            }
        }
        *positions = selected;
    } else {
        positions.truncate(POSITIONS);
    }
}
