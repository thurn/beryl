//! A cost part paid with any number of objects that have at least N card types among them
//! ([`Measure::CardTypes`]), as Nethergoyf's escape: "Exile any number of other cards from
//! your graveyard with four or more card types among them."
//!
//! Implements: CR 205.2b
//!
//! A card of more than one type counts for each of them
//! ([CR 205.2b](https://yawgatog.com/resources/magic-rules/#R2052b)): "Some objects have more
//! than one card type (for example, an artifact creature). Such objects satisfy the criteria
//! for any effect that applies to any of their card types." So the measure is the number of
//! types in the union of the cards' types, not a matching of one card to each type as
//! [`vellum_card::Taken::OneOfEachType`] needs.

use crate::bitboard::Bitboard;
use crate::card::{Measure, Types};
use crate::decision::{Candidates, OPTIONS, Opt};
use crate::engine::collapse_in_order;
use crate::fixed::Full;
use crate::layout::{Layout, Queue};
use crate::replacement::event::Sink;
use crate::state::{CastStep, Casting, State};
use crate::table::GameTable;

use super::super::costs::{graveyard_start, remember_cost_pick};
use super::{candidates_through, itself, part_being_paid, pay, pay_with_all, step, top};

/// The card types among `cards`.
fn types_among<L: Layout>(s: &State<L>, t: &GameTable, cards: Bitboard<L::Slot>) -> Types {
    cards.fold(Types::NONE, |types, slot| types.union(s.types(t, slot)))
}

/// How many card types are among `cards`.
fn count<L: Layout>(s: &State<L>, t: &GameTable, cards: Bitboard<L::Slot>) -> u8 {
    u8::try_from(types_among(s, t, cards).0.count_ones()).expect("at most sixteen types")
}

/// Whether `cards`, the objects that may pay the part, have the `n` card types it asks for
/// among them ([CR 601.2h](https://yawgatog.com/resources/magic-rules/#R6012h)): "The player
/// pays the total cost."
#[cold]
#[inline(never)]
pub(super) fn payable<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    cards: Bitboard<L::Slot>,
    n: u8,
) -> bool {
    count(s, t, cards) >= n
}

/// How many of the `n` card types the part asks for `picked` still lacks.
#[cold]
#[inline(never)]
pub(super) fn left<L: Layout>(s: &State<L>, t: &GameTable, picked: Bitboard<L::Slot>, n: u8) -> u8 {
    n.saturating_sub(count(s, t, picked))
}

/// The answers of [`CastStep::Objects`] for the part being paid, given the cards picked so
/// far.
///
/// Cards are picked from the bottom of the graveyard up, each above the last one picked, as
/// for the other costs that take graveyard cards (`parts::choices`), so that each set of cards
/// is one sequence of answers (§7.2). Until the picked cards have the `n` types, a card is
/// offered only when it adds a type they lack and the cards above it can still bring the
/// count to `n`. Every card of a smallest set adds a type that the set's other cards lack
/// (without it the set would still have the types), so every smallest set can still be
/// picked in this order. Once the count is met, [`Opt::Done`] ends the payment, first, so
/// that a rollout, which takes the first answer, exiles no more than it must; any card
/// above may still be added, since the cost takes "any number". Interchangeable cards are
/// one answer.
#[cold]
#[inline(never)]
pub(super) fn answers<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    c: &Casting<L>,
) -> Result<L::Queue<Opt<L>, OPTIONS>, Full> {
    let entry = top(s);
    let (action, chosen) = part_being_paid(t, entry, c);
    let Measure::CardTypes(n) = chosen.measure else {
        unreachable!("a part measured by card types");
    };
    let paying = step(c);
    let words = s.entry_words(entry);
    let able =
        candidates_through(s, t, c.player, itself(entry), action, chosen, words) & !paying.chosen;
    let graveyard = s.graveyard(c.player);
    let above = graveyard
        .get(graveyard_start(graveyard, &paying)..)
        .unwrap_or_default();
    let have = types_among(s, t, paying.chosen);
    let met = have.0.count_ones() >= u32::from(n);
    let enough = |types: Types| types.0.count_ones() >= u32::from(n);
    let mut out: L::Queue<Opt<L>, OPTIONS> = Default::default();
    if met {
        out.push(Opt::Done)?;
    }
    let offered = collapse_in_order(
        s,
        above.iter().enumerate().filter_map(|(i, &slot)| {
            if !able.contains(slot) {
                return None;
            }
            let types = s.types(t, slot);
            let completes = || {
                let rest = above[i..].iter().filter(|&&card| able.contains(card));
                enough(rest.fold(have, |all, &card| all.union(s.types(t, card))))
            };
            (met || (!types.minus(have).is_empty() && completes())).then_some(slot)
        }),
    );
    Candidates::<L>::extend_options(&mut out, offered, |out, slot| out.push(Opt::Object(slot)))?;
    Ok(out)
}

/// Applies an answer to the part: a card is added to those chosen, and [`Opt::Done`], or a
/// pick after which nothing is left to choose, pays the part with all of them at once and
/// turns to the next part ([CR 601.2h](https://yawgatog.com/resources/magic-rules/#R6012h)):
/// "The player pays the total cost."
#[cold]
#[inline(never)]
pub(super) fn perform<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    mut c: Casting<L>,
    option: Option<Opt<L>>,
) -> Result<(), Full> {
    let (action, chosen) = part_being_paid(t, top(s), &c);
    let Measure::CardTypes(n) = chosen.measure else {
        unreachable!("a part measured by card types");
    };
    let mut paying = step(&c);
    if let Some(Opt::Object(slot)) = option {
        remember_cost_pick(s.graveyard(c.player), &mut paying, slot);
        paying.left = left(s, t, paying.chosen, n);
        c.step = CastStep::Objects(paying);
        let more = answers(s, t, &c)?;
        if more.as_slice() != [Opt::Done] {
            s.ask(crate::state::Pending::Casting(c));
            return Ok(());
        }
    }
    pay_with_all(s, t, sink, action, chosen, c.player, paying.chosen)?;
    pay(s, t, sink, c, paying.part + 1)
}
