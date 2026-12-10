//! Card indices from the game’s original lists, and the constructors and accessors of a
//! [`GameTable`]'s decks and sideboards.
//!
//! Implements: none. Indexes main decks, sideboards and the cards they can create.

use vellum_card::definition::Shape;
use vellum_card::{CardDef, FACE_DOWN_COPY};

use crate::format::{DeckRole, Format};
use crate::ids::{CardId, Seat};

use super::{CardTable, Decklist, GameTable, TableError};

/// One list of game indices for each seat.
type Indices = Vec<Vec<usize>>;

impl GameTable {
    /// A table for a game of two, whose players' decks are `decks`, with no sideboards.
    /// Assigns indices in order of first appearance across the decks, then to the tokens
    /// and emblems they can create, and finally to [`vellum_card::FACE_DOWN_COPY`].
    /// [`crate::State::deal`] checks whether the decks fit the layout.
    pub fn new(
        format: Format,
        cards: &'static CardTable,
        decks: [&Decklist; 2],
    ) -> Result<Self, TableError> {
        Self::with_extra(format, cards, decks, &[])
    }

    /// [`GameTable::new`], with `extra` given game indices after the tokens and before
    /// [`vellum_card::FACE_DOWN_COPY`]: cards no deck holds that a tool puts into a game through the board
    /// door ([`crate::board::Board::set_card`]), as the present-cost benchmark puts a stand-in
    /// for each card it takes out of a position. A card already in the table keeps its index.
    pub fn with_extra(
        format: Format,
        cards: &'static CardTable,
        decks: [&Decklist; 2],
        extra: &[&'static CardDef],
    ) -> Result<Self, TableError> {
        Self::from_lists(format, cards, &decks, &[], extra)
    }

    /// A table for a game of two with separate main decks and sideboards. The cards of both
    /// lists, and every token or emblem they create, share the same game indices.
    pub fn with_sideboards(
        format: Format,
        cards: &'static CardTable,
        decks: [&Decklist; 2],
        sideboards: [&Decklist; 2],
    ) -> Result<Self, TableError> {
        Self::from_lists(format, cards, &decks, &sideboards, &[])
    }

    /// A table for a game of as many seats as `decks` has decks, seat `i` playing `decks[i]`
    /// and `sideboards[i]` (no sideboard for a seat past the end of `sideboards`). The format
    /// must allow that many seats ([`Format::seats`]).
    pub fn for_seats(
        format: Format,
        cards: &'static CardTable,
        decks: &[&Decklist],
        sideboards: &[&Decklist],
    ) -> Result<Self, TableError> {
        Self::from_lists(format, cards, decks, sideboards, &[])
    }

    /// How many seats the game has: one for each deck it was built from.
    #[inline]
    pub fn seats(&self) -> u8 {
        u8::try_from(self.decks.len()).expect("a seat count fits in u8")
    }

    /// A player's deck as game indices, in decklist order. In the shared-deck format the first
    /// player's is the shared library and the second player's is empty, and so is the deck of
    /// a seat nobody sits in.
    #[inline]
    pub fn deck<C: CardId>(&self, player: Seat) -> impl ExactSizeIterator<Item = C> + '_ {
        seat_list(&self.decks, player)
            .iter()
            .map(|&i| C::from_index(i))
    }

    /// A player's original sideboard as game indices, with one entry per copy.
    pub fn sideboard<C: CardId>(&self, player: Seat) -> impl ExactSizeIterator<Item = C> + '_ {
        seat_list(&self.sideboards, player)
            .iter()
            .map(|&i| C::from_index(i))
    }

    /// A sideboard occurrence by its position in the original list.
    pub fn sideboard_card<C: CardId>(&self, player: Seat, index: u8) -> Option<C> {
        seat_list(&self.sideboards, player)
            .get(usize::from(index))
            .map(|&i| C::from_index(i))
    }

    /// How many cards a player's deck has.
    #[inline]
    pub fn deck_len(&self, player: Seat) -> usize {
        seat_list(&self.decks, player).len()
    }
}

/// `player`'s list of `lists`, which is empty for a seat nobody sits in.
#[inline]
fn seat_list(lists: &[Vec<usize>], player: Seat) -> &[usize] {
    lists.get(player.index()).map_or(&[], Vec::as_slice)
}

/// The game indices of each seat's deck and sideboard, in the roles `format` gives its lists
/// ([`Format::decks`]). In the shared-deck format the first deck is the shared library, and a
/// second deck or a sideboard is refused.
pub(super) fn gather_lists(
    format: Format,
    cards: &'static CardTable,
    decks: &[&Decklist],
    sideboards: &[&Decklist],
    defs: &mut Vec<&'static CardDef>,
) -> Result<(Indices, Indices), TableError> {
    let seats = decks.len();
    if !format.seats().contains(seats) || sideboards.len() > seats {
        return Err(TableError::Seats { count: seats });
    }
    let no_sideboard: &Decklist = &[];
    let sideboards: Vec<&Decklist> = (0..seats)
        .map(|i| sideboards.get(i).copied().unwrap_or(no_sideboard))
        .collect();
    let count = |list: &Decklist| list.iter().map(|&(n, _)| usize::from(n)).sum::<usize>();
    let sideboard_fits = || {
        for (player, list) in Seat::ALL.into_iter().zip(&sideboards) {
            let count = count(list);
            if count > format.maximum_sideboard() {
                return Err(TableError::SideboardTooLarge { player, count });
            }
        }
        Ok(())
    };
    let mut indices = vec![Vec::new(); seats];
    let mut outside = vec![Vec::new(); seats];
    for &role in format.decks() {
        match role {
            DeckRole::Library => indices = gather_role(cards, decks, defs)?,
            DeckRole::Sideboard => {
                sideboard_fits()?;
                outside = gather_role(cards, &sideboards, defs)?;
            }
            DeckRole::SharedLibrary => {
                let later: usize = decks[1..].iter().map(|list| count(list)).sum();
                if later > 0 {
                    return Err(TableError::SecondDeck { count: later });
                }
                sideboard_fits()?;
                indices = gather_role(cards, decks, defs)?;
            }
        }
    }
    Ok((indices, outside))
}

/// The game indices of each seat's list of a role, counted in decklist order.
fn gather_role(
    cards: &'static CardTable,
    lists: &[&Decklist],
    defs: &mut Vec<&'static CardDef>,
) -> Result<Indices, TableError> {
    let mut indices: Indices = vec![Vec::new(); lists.len()];
    for (seat, list) in indices.iter_mut().zip(lists) {
        for &(count, name) in *list {
            let def = cards.get(name).ok_or(TableError::UnknownCard(name))?;
            let index = if let Some(i) = defs.iter().position(|d| std::ptr::eq(*d, def)) {
                i
            } else {
                defs.push(def);
                defs.len() - 1
            };
            seat.extend(std::iter::repeat_n(index, usize::from(count)));
        }
    }
    Ok(indices)
}

/// Index the tokens and emblems the cards can create and the combined back faces their meld
/// cards meld into, then the extra definitions. A meld card whose result `cards` does not
/// have can't meld in this game (see CR 701.42c), so the game is played without it.
pub(super) fn gather_extra(
    defs: &mut Vec<&'static CardDef>,
    cards: &'static CardTable,
    extra: &[&'static CardDef],
) {
    let mut i = 0;
    while i < defs.len() {
        let melded = match defs[i].shape {
            Shape::Meld { into, .. } => cards.get(into),
            Shape::Single
            | Shape::Transforming
            | Shape::Modal
            | Shape::Split { .. }
            | Shape::Adventure
            | Shape::Prepared
            | Shape::Flip
            | Shape::Melded
            | Shape::Designation(_) => None,
        };
        for &made in defs[i].tokens.iter().chain(melded.as_ref()) {
            if !defs.iter().any(|d| std::ptr::eq(*d, made)) {
                defs.push(made);
            }
        }
        i += 1;
    }
    for &def in extra {
        if !defs.iter().any(|d| std::ptr::eq(*d, def)) {
            defs.push(def);
        }
    }
    defs.push(&FACE_DOWN_COPY);
}
