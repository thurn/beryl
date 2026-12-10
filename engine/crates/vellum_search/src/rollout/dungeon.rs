//! Rollout choices for dungeons. Score the printed rooms without relying on card names.

use vellum_engine::card::{Ability, Behavior, Effect, Players, Purpose, Types};
use vellum_engine::state::Count;
use vellum_engine::{
    Choice, Decision, GameTable, Layout, Observation, Opt, SignedNumber as _, UnsignedNumber as _,
    Zone, ZoneKey,
};

use super::{LIBRARY_LOW, Pick, Policy};

/// Allow four ventures for each point drained, with room for setup and a stalled loop.
const CAST_SLACK: u64 = 12;
const VENTURES_PER_DRAIN: u64 = 4;
const CAST_LIMIT: u64 = 96;
/// Leave room for combat and the other decisions needed to finish the turn.
const TURN_DECISION_RESERVE: u16 = 100;

#[cold]
#[inline(never)]
pub(super) fn repeated_venture<L: Layout>(p: &Policy<'_, L>, slot: L::Slot) -> bool {
    let shown = p.obs.shown();
    // The life each opponent has lost, all of them together, since a drain hits each one.
    let lost = shown
        .opponents_of(p.me)
        .in_seat_order()
        .map(|o| shown.counted(Count::LifeLost, o).to_u64())
        .fold(0u64, u64::saturating_add);
    let limit = CAST_LIMIT.min(CAST_SLACK + VENTURES_PER_DRAIN * lost);
    let decisions_left = shown
        .profile()
        .limits
        .decisions_per_turn
        .saturating_sub(shown.budgets().decisions);
    (decisions_left <= TURN_DECISION_RESERVE
        || shown.counted(Count::SpellsCast, p.me).to_u64() >= limit)
        && ventures(p.t, p.obs, slot)
}

fn ventures<L: Layout>(t: &GameTable, obs: Observation<'_, L>, slot: L::Slot) -> bool {
    obs.card(slot).is_some_and(|card| {
        t.def(card)
            .tokens
            .iter()
            .any(|def| def.faces[0].types.contains(Types::DUNGEON))
    })
}

/// Keep the only way to venture again if the player can survive declining the discard.
#[cold]
#[inline(never)]
pub(super) fn keep_venturer<L: Layout>(
    t: &GameTable,
    obs: Observation<'_, L>,
    decision: &Decision<L>,
) -> bool {
    obs.shown().dungeon_place(decision.player).dungeon() != 0
        && obs.player(decision.player).life() > L::Life::from(2u8)
        && decision
            .about
            .sole()
            .is_some_and(|slot| ventures(t, obs, slot))
}

#[cold]
#[inline(never)]
pub(super) fn choose<L: Layout>(
    t: &GameTable,
    obs: Observation<'_, L>,
    decision: &Decision<L>,
    pick: &mut Pick<'_, '_>,
) -> Choice {
    let player = decision.player;
    let current = obs.shown().dungeon_place(player);
    let reserve = obs.library(player).len().saturating_sub(LIBRARY_LOW);
    // Draining is safe only when it would finish every opponent, the healthiest included.
    let opposing_life = obs
        .shown()
        .opponents_of(player)
        .in_seat_order()
        .map(|o| obs.player(o).life().to_i32_saturating())
        .max()
        .unwrap_or(0);
    let drain_is_safe =
        usize::try_from(opposing_life).is_ok_and(|life| life <= reserve) && reserve > 0;
    pick.choose(decision, |candidate| {
        let Opt::Number(number) = candidate.option()? else {
            return None;
        };
        let number = number.to_u8_saturating();
        if decision.prompt.purpose == Purpose::Dungeon {
            let (_, def) = t.dungeon::<L::Card>(number)?;
            let abilities = def.faces[0].abilities;
            let drains = drain_is_safe && abilities.iter().any(drains_opponents);
            return Some(i32::from(drains) * 32 - abilities.len() as i32);
        }
        let (_, def) = t.dungeon::<L::Card>(current.dungeon())?;
        let abilities = def.faces[0].abilities;
        let room = rooms(abilities).nth(usize::from(number))?;
        let length = path_length(abilities, room, 32);
        let hand = obs.zone(ZoneKey::Of(player, Zone::Hand));
        let must_discard = matches!(room.body(), Behavior::Data(Effect::Sequence(effects))
            if effects.iter().any(|effect| matches!(effect, Effect::Discard { .. })));
        let costs_venturer = must_discard && hand.sole().is_some_and(|slot| ventures(t, obs, slot));
        let makes_tokens = matches!(room.body(), Behavior::Data(Effect::CreateTokens { .. }));
        Some(
            i32::from(drains_opponents(room)) * 64 + i32::from(makes_tokens)
                - 2 * i32::from(length)
                - 32 * i32::from(costs_venturer),
        )
    })
}

fn rooms(abilities: &[Ability]) -> impl Iterator<Item = &Ability> {
    abilities
        .iter()
        .filter(|ability| ability.room_of().is_some())
}

fn path_length(abilities: &[Ability], ability: &Ability, remaining: u8) -> u8 {
    let Some(room) = ability.room_of() else {
        return remaining;
    };
    if remaining == 0 || room.is_bottommost() {
        return 0;
    }
    rooms(abilities)
        .filter(|next| {
            next.room_of()
                .is_some_and(|room_after| room.leads_to.contains(&room_after.name))
        })
        .map(|next| 1 + path_length(abilities, next, remaining - 1))
        .min()
        .unwrap_or(remaining)
}

fn drains_opponents(ability: &Ability) -> bool {
    fn drains(effect: &Effect) -> bool {
        match effect {
            Effect::LoseLife {
                player: Players::EachOpponent,
                ..
            } => true,
            Effect::Sequence(effects) => effects.iter().any(drains),
            _ => false,
        }
    }
    matches!(ability.body(), Behavior::Data(effect) if drains(effect))
}
