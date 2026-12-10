//! Taking a checkpoint's cards out of a new game's libraries, and putting the cards left in
//! each library in order ([`super::Checkpoint::arrange`]).

use vellum_engine::rng::SplitMix64;
use vellum_engine::{GameTable, Layout, Seat, State};

use super::Side;

/// Puts the cards left in `p`'s library in order, top first: those some player knows where
/// `side` says, the rest as `seed` shuffles them.
pub(super) fn arrange_library<L: Layout>(
    t: &GameTable,
    s: &mut State<L>,
    p: Seat,
    side: &Side,
    seed: u64,
) -> Result<(), String> {
    let mut rest = s.library(p).to_vec();
    if rest.len() != usize::from(side.library) {
        return Err(format!(
            "player {}'s library holds {} cards, not {}",
            p.get(),
            rest.len(),
            side.library
        ));
    }
    let mut order = vec![None; rest.len()];
    for k in &side.known {
        let i = rest
            .iter()
            .position(|&slot| s.definition_name(t, slot) == k.card)
            .ok_or_else(|| format!("player {}'s library has no {}", p.get(), k.card))?;
        let slot = rest.swap_remove(i);
        let at = order
            .get_mut(usize::from(k.depth))
            .ok_or_else(|| format!("no depth {} in player {}'s library", k.depth, p.get()))?;
        if at.replace(slot).is_some() {
            return Err(format!("two cards at depth {}", k.depth));
        }
        for q in s.seated().in_seat_order() {
            s.board().set_known(q, slot, k.by.contains(&q.get()));
        }
    }
    rest.sort_unstable();
    let mut shuffle = SplitMix64::new(seed ^ u64::from(p.get()));
    shuffle.shuffle(&mut rest);
    for slot in &rest {
        for q in s.seated().in_seat_order() {
            s.board().set_known(q, *slot, false);
        }
    }
    let mut rest = rest.into_iter();
    let order: Vec<_> = order
        .into_iter()
        .map(|slot| {
            slot.or_else(|| rest.next())
                .expect("as many slots as places")
        })
        .collect();
    s.board().order_library(p, &order);
    Ok(())
}

/// A slot of `player`'s library holding the card `name`, for `player` to take out of it to
/// their own hand, battlefield or exile. A card of a shared library is claimed for them, so it
/// goes to their zone and is theirs there, as a card a player draws or casts is.
pub(super) fn take_out<L: Layout>(
    t: &GameTable,
    s: &mut State<L>,
    player: Seat,
    name: &str,
) -> Result<L::Slot, String> {
    let slot = from_library(t, s, player, name)?;
    if s.shares_zones() {
        s.claim(slot, player);
    }
    Ok(slot)
}

/// A slot of `player`'s library holding the card `name`.
pub(super) fn from_library<L: Layout>(
    t: &GameTable,
    s: &State<L>,
    player: Seat,
    name: &str,
) -> Result<L::Slot, String> {
    s.library(player)
        .iter()
        .copied()
        .find(|&slot| s.definition_name(t, slot) == name)
        .ok_or_else(|| format!("player {}'s deck has no {name} left", player.get()))
}
