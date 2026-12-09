//! Picks of cards from a zone that is not the table: a hand, the top of a library, a library
//! searched, a graveyard. A library's cards and a graveyard's are laid out in a tray; the
//! viewer's own hand is picked where it lies. None answers by a click: each has a button that
//! confirms what is picked, and one that declines where the prompt may answer with nothing.
//! A search of cards that lie in two zones, a library and a graveyard, shows one zone at a time
//! behind a tab for each (`tabs.rs`); a search that exiles what it finds, of any zones, lays
//! them all out in one tray.

use std::collections::VecDeque;

use vellum_engine::card::{Measure, Place, Purpose};
use vellum_engine::{Layout, SlotId as _};
use vellum_messages::Msg;

use super::{Objects, Opens, Tabs, card};
use crate::prompt::held::{Table, offered};
use crate::prompt::{Lies, ObjectId, PartName};
use crate::protocol::{Candidate, DecisionView, Side, ZoneName};
use crate::script::Subject;

impl Objects {
    /// A choice of cards from the zone `decision`'s prompt says they lie in, the open decision
    /// on `table`:
    ///
    /// - a search of a library, of the cards it can find, which may find nothing
    ///   ([CR 701.23b](https://yawgatog.com/resources/magic-rules/#R70123b): "that player
    ///   isn't required to find some or all of those cards");
    /// - a look at the top of a library or at a hand that may take one of its cards: asked
    ///   whether, then which, as one prompt that may take nothing;
    /// - cards of the viewer's hand to discard, to put on the bottom after a mulligan
    ///   ([CR 103.5](https://yawgatog.com/resources/magic-rules/#R1035)) or to exile for a
    ///   cost, and a discard of one card of a kind in place of several;
    /// - cards of a graveyard to exile for a cost
    ///   ([CR 601.2h](https://yawgatog.com/resources/magic-rules/#R6012h): "The player pays the
    ///   total cost");
    /// - one of the cards on top of a library, as a manifest dread's
    ///   ([CR 701.62a](https://yawgatog.com/resources/magic-rules/#R70162a): "Look at the top
    ///   two cards of your library. Manifest one of them").
    ///
    /// A lone card a look or a search can take opens picked, except an optional exile
    /// from the player's own hand. The cards of an opening hand that can act open picked
    /// all, as Arena's "Opening Hand Actions" says: "You will take all available opening hand
    /// actions unless you deselect them." (`FHDdnadkX70 4:51.5`, `Jid9FrYiQSs 23:25.0`).
    pub(super) fn from_zone<L: Layout>(
        table: &Table<'_, L>,
        purpose: Purpose,
        decision: &DecisionView,
    ) -> Option<Objects> {
        let prompt = &decision.prompt;
        let lies = prompt.from?;
        let cards = table.laid_out(lies, table.record.count);
        let offered = offered(decision);
        let about = |&slot: &ObjectId| prompt.about.contains(&slot);
        let in_graveyard = lies.zone == ZoneName::Graveyard;
        let exile_cost = matches!(
            purpose,
            Purpose::ExileCost | Purpose::ExileOtherCost | Purpose::Delve
        );
        let (opens, takes) = match prompt.part {
            // A yes picks among the cards the question is about.
            PartName::Whether => (
                Opens::Whether,
                cards.iter().copied().filter(about).collect(),
            ),
            // Any card of the hand: one of those asked about alone, or the cards a no asks for.
            PartName::Instead => (
                Opens::Instead(cards.iter().copied().filter(about).map(card).collect()),
                cards.clone(),
            ),
            // A cost takes any of a graveyard's cards, whichever the engine offers first.
            PartName::Pick if exile_cost && in_graveyard => (Opens::Picks, cards.clone()),
            PartName::Pick => (Opens::Picks, table.takes(&cards, &offered)),
            _ => return None,
        };
        // A card offered that the cards laid out do not show is still one to pick.
        let missing = offered.iter().copied().filter(|slot| !takes.contains(slot));
        let takes: Vec<ObjectId> = match opens {
            Opens::Picks => takes.iter().copied().chain(missing).collect(),
            _ => takes,
        };
        let ends = (decision.candidates.iter()).any(|c| c.option == Candidate::Done);
        let all = u16::try_from(takes.len()).unwrap_or(u16::MAX);
        // A cost that asks for card types among the cards takes any number of them.
        let types_need = types_asked(table).filter(|_| exile_cost && in_graveyard);
        let most = match opens {
            Opens::Instead(_) => table.record.most.min(all),
            _ if types_need.is_some() => all,
            _ => table.record.most.max(1).min(all),
        };
        let searched = searches(table, purpose, lies, &offered);
        let own_hand = lies
            == Lies {
                player: Side::You,
                zone: ZoneName::Hand,
            };
        let tray = if own_hand {
            Vec::new()
        } else if searched {
            // What a search can find, by name: the library's order is not the viewer's to
            // learn ([CR 701.24a](https://yawgatog.com/resources/magic-rules/#R70124a): the
            // shuffle that follows leaves it so "that no player knows their order").
            let name = |&slot: &ObjectId| table.object(slot).and_then(|o| o.name.clone());
            let mut found = takes.clone();
            found.sort_by_key(|slot| (name(slot), *slot));
            found
        } else {
            cards.clone()
        };
        // A search whose cards lie in two zones shows one at a time, behind a tab for each,
        // except one that exiles what it finds: Arena's "Exile" fans the cards of all the zones
        // searched together (`tovCPHl-gOM 40:24.0`).
        let exiles = purpose == Purpose::Search && table.record.places[0] == Place::Exile;
        let tabs = (searched && !exiles)
            .then(|| Tabs::zones(table, &tray))
            .flatten();
        let optional_hand_exile = own_hand
            && purpose == Purpose::Look
            && table.record.places[0] == Place::Exile
            && (ends || opens == Opens::Whether);
        let lone = matches!(purpose, Purpose::Look | Purpose::Search)
            && takes.len() == 1
            && !optional_hand_exile;
        let pile = (opens == Opens::Picks && exile_cost && in_graveyard && types_need.is_none())
            .then(|| Pile::of(table, &cards));
        let type_picks = type_picks(table, purpose, types_need, &takes);
        Some(Objects {
            purpose,
            title: if types_need.is_some() {
                Msg::prompt_exile_card_types_title()
            } else {
                prompt.title.clone()
            },
            eligible: takes.iter().copied().map(card).collect(),
            tray,
            tabs,
            type_picks,
            types_need,
            least: if ends || opens == Opens::Whether {
                0
            } else {
                most
            },
            most,
            picked: opens_picked(purpose, lone, &takes),
            opens,
            ends,
            confirmed: true,
            pile,
            friendly: None,
            warned: Vec::new(),
            aimed: Vec::new(),
            confirm: prompt.words.confirm.clone(),
            several: prompt.words.counted.clone(),
            decline: prompt.words.decline.clone(),
            cancel: (decision.cancellable && (purpose == Purpose::Discard || exile_cost))
                .then(|| prompt.words.cancel.clone()),
            may_target: false,
        })
    }
}

/// The card types of each card a pick may take, for a choice that takes one card of each type
/// or a cost that asks for card types among them; none for any other.
fn type_picks<L: Layout>(
    table: &Table<'_, L>,
    purpose: Purpose,
    types_need: Option<u8>,
    takes: &[ObjectId],
) -> Vec<(ObjectId, vellum_engine::card::Types)> {
    if purpose != Purpose::TakeByType && types_need.is_none() {
        return Vec::new();
    }
    takes
        .iter()
        .filter_map(|&slot| {
            let object = L::Slot::from_num(slot.0)?;
            Some((slot, table.shown.types(table.t, object)))
        })
        .collect()
}

/// The number of card types a cost being paid asks for among the cards it exiles, if it asks
/// for any ([`Measure::CardTypes`]).
fn types_asked<L: Layout>(table: &Table<'_, L>) -> Option<u8> {
    let (_, chosen, _) = vellum_engine::chosen_cost_being_paid(table.shown, table.t)?;
    match chosen.measure {
        Measure::CardTypes(n) => Some(n),
        _ => None,
    }
}

/// The cards of `takes` a pick from a zone opens with picked: every one for an opening hand's
/// actions, the lone card a look or a search can take, or none.
fn opens_picked(purpose: Purpose, lone: bool, takes: &[ObjectId]) -> Vec<Subject> {
    if purpose == Purpose::OpeningHand {
        takes.iter().copied().map(card).collect()
    } else if lone {
        vec![card(takes[0])]
    } else {
        Vec::new()
    }
}

/// A pile whose cards the engine takes from the bottom up, each above the one before, so
/// that every set of cards is one sequence of answers (`vellum_engine`'s `exile_choices`): a
/// graveyard a cost exiles cards from. Of interchangeable cards it offers the lowest, and it
/// asks nothing where one answer is left.
#[derive(Clone, Debug)]
pub(super) struct Pile {
    /// The cards from the bottom up, each with its kind: the place in the pile of the lowest
    /// card it is interchangeable with.
    cards: Vec<(ObjectId, usize)>,
}

impl Pile {
    /// The pile of `cards`, listed from the top down, on `table`.
    fn of<L: Layout>(table: &Table<'_, L>, cards: &[ObjectId]) -> Pile {
        let up: Vec<ObjectId> = cards.iter().rev().copied().collect();
        let kind = |i: usize| {
            (0..i)
                .find(|&lower| !table.takes(&up[i..=i], &up[lower..=lower]).is_empty())
                .unwrap_or(i)
        };
        Pile {
            cards: (up.iter().enumerate())
                .map(|(i, &slot)| (slot, kind(i)))
                .collect(),
        }
    }

    /// The picks the engine asks for, in its order, that take cards of the kinds of `picked`,
    /// as many of each: at each pick it offers the cards above the last taken that leave
    /// enough above them for the picks to come. A card of a kind still wanted is taken as the
    /// lowest of its kind offered, which leaves every later choice the picked one would; a
    /// pick with one kind to offer is not asked, and so is not among these.
    pub(super) fn asked(&self, picked: &[Subject]) -> VecDeque<Subject> {
        let kind_of = |on: &Subject| {
            let (_, kind) = (self.cards.iter()).find(|(slot, _)| card(*slot) == *on)?;
            Some(*kind)
        };
        let mut wanted: Vec<usize> = picked.iter().filter_map(kind_of).collect();
        let mut left = self.cards.clone();
        let mut from = 0;
        let mut asked = VecDeque::new();
        while !wanted.is_empty() && left.len() >= from + wanted.len() {
            let offered = &left[from..=left.len() - wanted.len()];
            let Some((kind, w)) = (offered.iter())
                .find_map(|(_, kind)| Some((*kind, wanted.iter().position(|k| k == kind)?)))
            else {
                break;
            };
            let lowest = (offered.iter())
                .position(|&(_, k)| k == kind)
                .expect("a card of the kind is offered");
            if offered.iter().any(|&(_, k)| k != kind) {
                asked.push_back(card(offered[lowest].0));
            }
            wanted.swap_remove(w);
            left.remove(from + lowest);
            from += lowest;
        }
        asked
    }
}

/// Whether a choice for `purpose` of the cards that lie as `lies` searches: a whole library, or
/// several zones, such as a graveyard, a hand and a library, where some card of `offered`,
/// those the open decision on `table` offers, lies elsewhere than as `lies`. A search of several
/// zones lays out what it can find in all of them, as a search of a library does.
fn searches<L: Layout>(
    table: &Table<'_, L>,
    purpose: Purpose,
    lies: Lies,
    offered: &[ObjectId],
) -> bool {
    let elsewhere = |slot: &ObjectId| {
        (table.object(*slot)).is_some_and(|o| o.zone != lies.zone || o.owner != lies.player)
    };
    let several = purpose == Purpose::Search && offered.iter().any(elsewhere);
    (lies.zone == ZoneName::Library || several) && table.record.count == 0
}
