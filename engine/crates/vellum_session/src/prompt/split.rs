//! The split shape: cards dealt out between two piles, in an order where a pile keeps one.
//!
//! A scry deals the cards looked at between the bottom of the library and its top; a look
//! that takes some puts those in the hand and the rest on the bottom; cards put back go from
//! the hand onto the library. The prompt's two piles are its record's two places, in that
//! order, and every card opens in the second: on top as it lies, or in the hand it stays in.
//! A click on a card sends it to the other pile, and a drop puts it in a pile at a place.
//!
//! A look that takes some cards out of the library and leaves the rest there is a pick, as
//! Arena asks it ("Put two of them into your hand.", `AhTcvQ-lQQQ 11:11.5`): the screen lays
//! the cards out in one fan as they were dealt, those taken are marked selected, and the
//! button counts them. A card clicked back goes back to its place among the rest, so the rest
//! go to the library in the order the fan shows them.
//!
//! The engine asks for the first pile's cards one at a time, then for the order of the
//! second's ([`Part::First`], [`Part::Second`]): the run makes those picks from the piles as
//! they stand.
//!
//! A prompt that opens at its second part with the cards bound for the library is an order of
//! one pile, Arena's "Order Cards" ("Drag cards to order them on top of your library.",
//! `Qrd11-wXZrk 8:04.0`): Arena lays the cards in a row with "Bottom" under its left end and
//! "Top" under its right ([`end_words`]), so the library's top card is the rightmost. The pile
//! is listed as the row shows it, the bottom card first ([`Split::rising`]), so that a drop's
//! place in it is the place the player sees.

use vellum_engine::Layout;
use vellum_engine::card::{Part, Place, Purpose};
use vellum_messages::Msg;

use super::held::{Clicked, Run, Step, Table, Want, offered};
use super::wording::counted;
use super::wording::{end_words, pile_word};
use super::{
    ButtonId, ButtonKind, Click, Marked, PartName, Pile, PlaceName, PromptButton, PromptView,
};
use super::{ObjectId, ShapeBody};
use crate::protocol::{Candidate, DecisionView};
use crate::script::{Mark, Subject};

/// The state of a prompt of the split shape.
#[derive(Clone, Debug)]
pub(crate) struct Split {
    purpose: Purpose,
    /// The first destination's pile, then the second's.
    piles: [Pile; 2],
    /// Every card, as the prompt opened: the order a pick's cards are laid out in.
    dealt: Vec<ObjectId>,
    /// The first pile takes cards out of the library and the second leaves them there: the
    /// prompt is a pick of the first pile's cards.
    chooses: bool,
    /// The first pile's picks offer an end: it takes any number of the cards.
    ends: bool,
    /// The second pile is the one pile of an order on the library, and is listed the bottom
    /// card first, as the screen shows it from left to right.
    rising: bool,
    confirm: Msg,
}

/// The order a pile's cards are picked in.
enum Picks {
    /// As listed, the top first: each goes under the one before.
    Down,
    /// From the last listed up: each goes on the one before.
    Up,
    /// Any: the pile keeps no order.
    Any,
    /// None: the cards stay where they are.
    None,
}

fn picks(place: Option<PlaceName>) -> Picks {
    let Some(place) = place else {
        return Picks::None;
    };
    match place {
        PlaceName::Top | PlaceName::Bottom => Picks::Down,
        PlaceName::OnTop => Picks::Up,
        PlaceName::Hand | PlaceName::Graveyard | PlaceName::Exile | PlaceName::Battlefield => {
            Picks::Any
        }
    }
}

impl Split {
    /// The state the split prompt of `decision`, the open decision on `table`, opens in:
    /// every card in the second pile. A prompt that opens at its second part, the first
    /// pile's picks made, has that pile closed and empty.
    pub(crate) fn open<L: Layout>(table: &Table<'_, L>, decision: &DecisionView) -> Option<Split> {
        let prompt = &decision.prompt;
        let first = match prompt.part {
            PartName::First => true,
            PartName::Second => false,
            _ => return None,
        };
        let offered = offered(decision);
        // The cards still to deal out lie together: on top of the library, where the first
        // not among the picks ends them, or in the hand. Cards an effect put on the bottom,
        // which their owner arranges there, lie at the bottom, and are listed from the top
        // down too.
        let lies = prompt.from?;
        let at_bottom = table.record.places == [Place::Bottom; 2];
        let laid = if at_bottom {
            table.laid_at_bottom(lies, table.record.count)
        } else {
            table.laid_out(lies, table.record.count)
        };
        let mut cards: Vec<ObjectId> = (laid.into_iter())
            .take_while(|&slot| !table.takes(&[slot], &offered).is_empty())
            .collect();
        let ends = (decision.candidates.iter()).any(|c| c.option == Candidate::Done);
        let all = u16::try_from(cards.len()).unwrap_or(u16::MAX);
        let record = &table.d?.prompt;
        let purpose = record.purpose;
        let [to, rest] = table.record.places.map(PlaceName::of);
        // An order of one pile has the words of its ends where a split has its piles' names.
        let rising = end_words(record).is_some();
        let [to_label, rest_label] = if rising {
            record.places.map(|place| pile_word(purpose, place))
        } else {
            prompt.words.piles.clone()
        };
        if rising {
            cards.reverse();
        }
        let stays = matches!(rest, Some(PlaceName::Top | PlaceName::Bottom));
        let chooses =
            purpose != Purpose::Surveil && first && stays && matches!(picks(to), Picks::Any);
        Some(Split {
            dealt: cards.clone(),
            chooses,
            purpose,
            piles: [
                Pile {
                    place: to,
                    label: to_label,
                    cards: Vec::new(),
                    exactly: (first && !ends).then_some(table.record.most.min(all)),
                    closed: !first,
                },
                Pile {
                    place: rest,
                    label: rest_label,
                    cards,
                    exactly: None,
                    closed: false,
                },
            ],
            ends,
            rising,
            confirm: prompt.words.confirm.clone(),
        })
    }

    /// The pile `slot` is in, and where in it.
    fn find(&self, slot: ObjectId) -> Option<(usize, usize)> {
        (self.piles.iter().enumerate())
            .find_map(|(pile, p)| Some((pile, p.cards.iter().position(|&c| c == slot)?)))
    }

    /// Moves the card in `slot` to pile `to`, before what is at `at` there now, or to its end.
    fn drop(&mut self, slot: ObjectId, to: usize, at: Option<usize>) -> Clicked {
        let Some((from, i)) = self.find(slot) else {
            return Clicked::Same;
        };
        let Some(pile) = self.piles.get(to) else {
            return Clicked::Same;
        };
        let len = pile.cards.len();
        let at = at.unwrap_or(len);
        let full = pile.exactly.is_some_and(|n| len >= usize::from(n));
        if self.piles[from].closed || pile.closed || at > len || (from != to && full) {
            return Clicked::Same;
        }
        // Within a pile, what lay after the card lies one sooner once it is taken out.
        let at = if from == to && at > i { at - 1 } else { at };
        if from == to && at == i {
            return Clicked::Same;
        }
        self.piles[from].cards.remove(i);
        self.piles[to].cards.insert(at, slot);
        Clicked::Changed
    }

    /// Whether each pile that takes a number of cards holds it.
    fn ready(&self) -> bool {
        (self.piles.iter()).all(|p| p.exactly.is_none_or(|n| p.cards.len() == usize::from(n)))
    }

    pub(crate) fn click(&mut self, click: Click) -> Clicked {
        match click {
            // To the other pile, at its end; in a pick, one put back goes back to its place
            // among the rest.
            Click::On {
                on: Subject::Object { slot },
            } => match self.find(slot) {
                Some((0, _)) if self.chooses => {
                    let dealt = |card: &ObjectId| self.dealt.iter().position(|c| c == card);
                    let at = (self.piles[1].cards.iter())
                        .filter(|card| dealt(card) < dealt(&slot))
                        .count();
                    self.drop(slot, 1, Some(at))
                }
                Some((from, _)) => self.drop(slot, 1 - from, None),
                None => Clicked::Same,
            },
            Click::Drop {
                on: Subject::Object { slot },
                pile,
                at,
            } => self.drop(slot, usize::from(pile), Some(usize::from(at))),
            Click::Button {
                button: ButtonId::Confirm,
            } if self.ready() => Clicked::Answers(self.run()),
            _ => Clicked::Same,
        }
    }

    /// The picks that deal the cards out as the piles stand: the first pile's cards, and the
    /// end of them where the engine offers one and cards are left; then the second's, the
    /// last going unasked as the one left. A pile that keeps an order is picked in it, from
    /// its cards listed the top first.
    fn run(&self) -> Run {
        let [first, second] = &self.piles;
        let mut steps = Vec::new();
        if !first.closed {
            steps.extend(picked(Part::First, first.place, &first.cards));
            if self.ends && !second.cards.is_empty() {
                steps.push(Step::One(Part::First, Want::Done));
            }
        }
        let mut rest = second.cards.clone();
        if self.rising {
            rest.reverse();
        }
        let asked = rest.len().saturating_sub(1);
        steps.extend(picked(Part::Second, second.place, &rest[..asked]));
        Run::new(self.purpose, steps)
    }

    /// Writes the state into `view`: every card that can be moved is eligible, but for a
    /// pick's cards taken, which are selected. The button counts those.
    pub(crate) fn show(&self, view: &mut PromptView) {
        view.marks = (self.piles.iter().enumerate())
            .filter(|(_, pile)| !pile.closed)
            .flat_map(|(at, pile)| pile.cards.iter().map(move |&slot| (at, slot)))
            .map(|(at, slot)| Marked {
                on: Subject::Object { slot },
                mark: if self.chooses && at == 0 {
                    Mark::Selected
                } else {
                    Mark::Eligible
                },
            })
            .collect();
        let ready = self.ready();
        let picked = self.piles[0].cards.len();
        view.buttons = vec![PromptButton {
            id: ButtonId::Confirm,
            label: counted(&self.confirm, picked, 0),
            caption: Msg::default(),
            enabled: ready,
            primary: ready,
            kind: ButtonKind::Other,
        }];
        view.body = ShapeBody::Split {
            piles: self.piles.to_vec(),
        };
    }
}

/// The picks of `part` that put `cards`, a pile's as listed, in `place`; none for no cards.
fn picked(part: Part, place: Option<PlaceName>, cards: &[ObjectId]) -> Option<Step> {
    let cards = cards.iter().map(|&slot| Subject::Object { slot });
    if cards.len() == 0 {
        return None;
    }
    match picks(place) {
        Picks::Down => Some(Step::InTurn(part, cards.collect())),
        Picks::Up => Some(Step::InTurn(part, cards.rev().collect())),
        Picks::Any => Some(Step::Among(part, cards.collect())),
        Picks::None => None,
    }
}
