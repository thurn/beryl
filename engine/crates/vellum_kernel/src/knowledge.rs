//! What each player knows: looking at, revealing and forgetting cards (architecture §13;
//! the crate's contract, "Mutators"). A card a player is about to learn has its identity
//! settled first ([`chance`]), so a save replays what was seen.
//!
//! See [CR 400.2](https://yawgatog.com/resources/magic-rules/#R4002): "Public zones are zones in
//! which all players can see the cards' faces ... Hidden zones are zones in which not all
//! players can be expected to see the cards' faces." The zone moves keep what a zone tells
//! every player ([`crate::zone`]); these are the other ways a player learns or forgets a card.
//!
//! Implements: CR 406.3, CR 701.20a, CR 701.20e

use vellum_card::FaceIx;

use crate::bitboard::Bitboard;
use crate::chance;
use crate::event::{Event, Sink};
use crate::ids::Seat;
use crate::layout::{Layout, Table};
use crate::player_set::PlayerSet;
use crate::players::seated_entries;
use crate::state::State;

/// A face shown by an explicit look, with its audience and its place in that look.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct LookedAt<L: Layout> {
    pub viewer: Seat,
    pub sharer: Option<Seat>,
    pub slot: L::Slot,
    pub card: L::Card,
    pub face: FaceIx,
    pub first: bool,
    /// The look's entire set is moving to hand without a pick.
    pub automatic: bool,
}

impl Copy for LookedAt<crate::Small> {}

impl<L: Layout> LookedAt<L> {
    /// Whether `seat` may see the captured face.
    pub fn visible_to(&self, seat: Seat) -> bool {
        seat == self.viewer || Some(seat) == self.sharer
    }
}

impl<L: Layout> State<L> {
    /// Reveals a card to every player
    /// ([CR 701.20a](https://yawgatog.com/resources/magic-rules/#R70120a)): "To reveal a card,
    /// show that card to all players for a brief time." Each player knows it from then on,
    /// until it is shuffled or otherwise hidden anew. `player` is the one whose effect reveals
    /// it, which the UI uses to show the card to the others only.
    pub fn reveal(&mut self, sink: &mut Sink<L>, player: Seat, slot: L::Slot) {
        chance::settle(self, sink, slot);
        for k in seated_entries(self.seated(), &mut self.knowledge) {
            k.insert(slot);
        }
        if sink.records() {
            let object = self.object(slot);
            sink.note(Event::Reveal {
                player,
                slot,
                card: object.card,
                face: object.face(),
            });
        }
    }

    /// `player` looks at the cards and remembers them. [CR 701.20e]: "the card is shown only
    /// to the specified player." A player who controls their decisions can also see the cards
    /// (see CR 724.4). A library and a hand are hidden zones
    /// (see [CR 400.2](https://yawgatog.com/resources/magic-rules/#R4002)), "zones in which not
    /// all players can be expected to see the cards' faces."
    ///
    /// [CR 701.20e]: https://yawgatog.com/resources/magic-rules/#R70120e
    pub fn look(&mut self, sink: &mut Sink<L>, player: Seat, cards: Bitboard<L::Slot>) {
        chance::settle_all(self, sink, cards);
        self.knowledge[player.index()] |= cards;
        if let Some(sharer) = self.sharer(player) {
            self.knowledge[sharer.index()] |= cards;
        }
    }

    /// Performs an explicit look and records its faces before any later move or shuffle.
    /// See [CR 701.20e]: "the card is shown only to the specified player."
    ///
    /// [CR 701.20e]: https://yawgatog.com/resources/magic-rules/#R70120e
    pub fn look_and_record(&mut self, sink: &mut Sink<L>, player: Seat, cards: Bitboard<L::Slot>) {
        self.look(sink, player, cards);
        if sink.records() {
            self.record_look(sink, player, cards, false);
        }
    }

    /// Records faces from a completed look for a sink that asks for automatic looks.
    #[inline]
    pub fn record_automatic_look(
        &self,
        sink: &mut Sink<L>,
        player: Seat,
        cards: Bitboard<L::Slot>,
    ) {
        if sink.records_automatic_looks() {
            self.record_look(sink, player, cards, true);
        }
    }

    #[cold]
    fn record_look(
        &self,
        sink: &mut Sink<L>,
        viewer: Seat,
        cards: Bitboard<L::Slot>,
        automatic: bool,
    ) {
        let sharer = self.sharer(viewer);
        // The faces are recorded top of the library first. Slot numbers are only handles
        // (a rules result never depends on which slot an object occupies), so the order must
        // come from the libraries, not from the bitboard's slot order. Cards outside a
        // library follow in slot order.
        let mut ordered: Vec<L::Slot> = Vec::new();
        for seat in self.seated().in_seat_order() {
            for &slot in self.library(seat).iter().rev() {
                if cards.contains(slot) && !ordered.contains(&slot) {
                    ordered.push(slot);
                }
            }
        }
        for slot in cards.iter() {
            if !ordered.contains(&slot) {
                ordered.push(slot);
            }
        }
        for (i, slot) in ordered.into_iter().enumerate() {
            let object = self.object(slot);
            sink.note(Event::LookedAt(LookedAt {
                viewer,
                sharer,
                slot,
                card: object.card,
                face: if object.face() == FaceIx::DOWN {
                    FaceIx::FRONT
                } else {
                    object.face()
                },
                first: i == 0,
                automatic,
            }));
        }
    }

    /// `player` no longer knows the card in `slot`, as when a permanent they knew enters
    /// face down under another player's control
    /// (see [CR 708.5](https://yawgatog.com/resources/magic-rules/#R7085)): "You can't look at
    /// face-down cards in any other zone or face-down spells or permanents controlled by
    /// another player."
    pub fn forget(&mut self, player: Seat, slot: L::Slot) {
        self.knowledge[player.index()].remove(slot);
    }

    /// Turns the card in `slot`, just moved to exile, face down ([CR 406.3]): "Cards “exiled
    /// face down” can’t be examined by any player except when instructions allow it." Foretell
    /// lets its owner look at the card (see [CR 702.143a]), so the players who knew the card
    /// before it moved, `knew`, still know it, and no other player does. A card that left a hand also
    /// takes with it what the other players knew of where each card in that hand is, so they
    /// can't tell which one it was (as [`State::hide_choice_from_hand`]).
    ///
    /// While face down in exile it has no characteristics (see CR 406.3): filters read none of
    /// its face's ([`crate::filter::Evaluate`]). It is turned face up as it leaves exile, as
    /// every face-down object is ([`State::move_object`]).
    ///
    /// [CR 406.3]: https://yawgatog.com/resources/magic-rules/#R4063
    /// [CR 702.143a]: https://yawgatog.com/resources/magic-rules/#R702143a
    pub fn turn_face_down_in_exile(&mut self, slot: L::Slot, knew: PlayerSet, from_hand: bool) {
        debug_assert_eq!(self.object(slot).zone, crate::state::Zone::Exile);
        self.object_mut(slot).face = FaceIx::DOWN;
        if from_hand {
            self.hide_choice_from_hand(slot);
        }
        for player in self.players().in_seat_order() {
            if !knew.contains(player) {
                self.forget(player, slot);
            }
        }
    }

    /// Gives each player back what they knew at an earlier moment, for
    /// [`State::resume_resolution`]. Returns the cards some player knew beyond that: what the
    /// earlier runs revealed, which chance must not count as revealed again ([`chance`]).
    pub(crate) fn restore_knowledge(
        &mut self,
        knowledge: L::PerPlayer<Bitboard<L::Slot>>,
    ) -> Bitboard<L::Slot> {
        let earlier = knowledge.iter().fold(Bitboard::EMPTY, |all, &k| all | k);
        let revealed = self.known_to_someone() & !earlier;
        self.knowledge = knowledge;
        revealed
    }

    /// The slots whose identity some player knows.
    #[inline]
    pub(crate) fn known_to_someone(&self) -> Bitboard<L::Slot> {
        self.knowledge
            .iter()
            .fold(Bitboard::EMPTY, |all, &k| all | k)
    }

    /// What `run`, a copy of this state played on, showed a player stays known here
    /// (architecture §7.3): the cards a paused resolution revealed before its question.
    ///
    /// A slot keeps its identity through the moves of a run, so a card seen there is the
    /// card this state holds in that slot, unless something random dealt identities anew (a
    /// shuffle, a random order); then only a slot that is still the same object counts.
    /// Identities are dealt only from the shuffle stream ([`State::rebind_at_random`]). A card
    /// picked at random or a coin flip deals none, and a paused resolution replays them from
    /// its record ([`crate::state::Resolving`], "Random outcomes"), so the card a random pick
    /// showed stays known.
    pub fn keep_seen(&mut self, run: &State<L>) {
        let random = run.rng.shuffle != self.rng.shuffle;
        for p in self.seated().in_seat_order() {
            let gained = run.knowledge[p.index()] & !self.knowledge[p.index()];
            for slot in gained.iter() {
                let (now, then) = (self.object(slot), run.object(slot));
                if now.zone != crate::state::Zone::Nowhere
                    && now.card == then.card
                    && (!random || now.incarnation == then.incarnation)
                {
                    self.knowledge[p.index()].insert(slot);
                }
            }
        }
    }
}
