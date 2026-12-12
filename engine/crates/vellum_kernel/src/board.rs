//! The board door: arranging a position by hand, for scenarios and tests (architecture
//! §17.1) and for a saved game rebuilt from a turn-start checkpoint (§14): the turn and step,
//! where each card is, life totals and tapped permanents. None of this is a rules action, no
//! player decides anything and no event says it happened; the moves still go through the zone
//! chokepoints, so identities, knowledge and zone membership stay in agreement.
//!
//! [`State::board`] is the one way in (the crate's contract, "The board door"). Rules code
//! and card bodies never open it: a search for `.board()` finds whoever does.
//!
//! Implements: none. The board sets up positions for fixtures and saved games.

use vellum_card::FaceIx;

use crate::copiable::additions::Addition;
use crate::event::Sink;
use crate::fixed::Full;
use crate::ids::{Seat, SlotId};
use crate::layout::{Layout, PileCards, Piles, Queue};
use crate::players::seated_entries;
use crate::query::Copiable;
use crate::stack::StackItem;
use crate::state::{
    Count, CounterKind, Flag, ManaPool, Memo, MulliganStatus, Pending, State, Tracker, TurnStep,
    Zone,
};
use crate::table::GameTable;
use crate::zone::Place;

/// Lent by [`State::board`]: the handle that arranges a position with no event and no rules
/// action.
pub struct Board<'a, L: Layout>(&'a mut State<L>);

/// A way [`Board::corrupt`] breaks an object.
#[doc(hidden)]
#[derive(Clone, Copy, Debug)]
pub enum Corruption {
    /// Says the object is in a zone it is not listed in.
    Zone(Zone),
    /// Taps it wherever it is.
    Tapped,
    /// Takes the top card off its owner's library list, leaving that card a member.
    Unlisted,
}

impl<L: Layout> State<L> {
    /// Opens the board door, for scenarios, checkpoints, tools and tests.
    #[inline]
    pub fn board(&mut self) -> Board<'_, L> {
        Board(self)
    }

    /// What of the game, beyond what a turn-start checkpoint records of its board, rebuilding
    /// from that board before this turn began would lose, in words, if anything: an effect
    /// lasting past the turn's beginning, a delayed trigger waiting, a permission to cast, a
    /// phased-out permanent, the cards of a merged permanent, a sideboard card brought into the
    /// game or a revealed companion. Call it as a turn begins, once the active player's permanents have untapped. The abilities
    /// the turn's beginning triggered are no loss: beginning the turn again triggers them
    /// again. Nothing else on [`State`] outlasts a turn: the stack is empty between turns,
    /// combat and per-turn counts end with the turn, and summoning sickness is on the board.
    pub fn off_board(&self, t: &GameTable) -> Option<String> {
        if self.turn.step != TurnStep::Upkeep {
            return Some(format!("the {:?} step, not the upkeep", self.turn.step));
        }
        if self.turn.after_extra.is_some() || self.turn.starting_draw_later {
            return Some("a changed turn order".to_owned());
        }
        if self.pending != Pending::None {
            return Some("a question open".to_owned());
        }
        if let Some(entry) = self.stack.as_slice().first() {
            return Some(format!("{} on the stack", t.def(entry.card()).name));
        }
        if let Some(d) = self.delayed.as_slice().first() {
            return Some(format!("a delayed trigger of {}", t.def(d.of.card).name));
        }
        if let Some(d) = self.triggers.as_slice().iter().find(|d| {
            let ability = d.of.ability.of_face(t.def(d.of.card).face(d.of.face));
            ability.trigger().is_some_and(|trigger| trigger.delayed)
        }) {
            return Some(format!("a delayed trigger of {}", t.def(d.of.card).name));
        }
        if let Some(row) = self.departed_spells.as_slice().first() {
            let name = t.def(row.entry.card()).name;
            return Some(format!("{name} kept as it left the stack"));
        }
        if let Some(row) = self.last_known.as_slice().first() {
            let name = t.def(row.copiable.record(t).0).name;
            return Some(format!("the last-known information of {name}"));
        }
        if let Some(slot) = self.phased_out.iter().next() {
            let name = t.def(self.object(slot).card).name;
            return Some(format!("{name} phased out"));
        }
        // The board records a merged permanent's own card only, not the cards under or over
        // it (see CR 731.2), which are in no zone a checkpoint lists.
        let merged = self.battlefield.as_slice().iter();
        if let Some(&slot) = merged
            .into_iter()
            .find(|&&slot| self.pile(slot).next().is_some())
        {
            let name = t.def(self.object(slot).card).name;
            return Some(format!("{name} merged with other cards"));
        }
        // A game rebuilt from the board is dealt again with every sideboard card outside the
        // game (see CR 400.11a), so the board loses only the sideboard cards that have entered
        // this game and a companion revealed before it began.
        if !self.sideboard_taken.is_empty() {
            return Some("a sideboard card brought into the game".to_owned());
        }
        if self.sideboard_taken.has_companion() {
            return Some("a revealed companion".to_owned());
        }
        self.stores_lingering(t)
    }
}

impl<L: Layout> Board<'_, L> {
    /// Skips the start of the game and puts it at `step` of turn `turn`, with `active` the
    /// active player and holding priority, and both opening hands kept. The step's turn-based
    /// actions are not performed: the game is already in it. Call it on a new state, before
    /// any decision is answered.
    ///
    /// Each seated player takes one turn in turn order from the starting player (see [CR 103.1]),
    /// so in a game of two `active` takes the odd-numbered turns.
    ///
    /// The step must be one where players get priority: see [CR 502.4]: "No player receives priority
    /// during the untap step", and see [CR 514.3]: "Normally, no player receives priority during the
    /// cleanup step".
    ///
    /// [CR 103.1]: https://yawgatog.com/resources/magic-rules/#R1031
    /// [CR 502.4]: https://yawgatog.com/resources/magic-rules/#R5024
    /// [CR 514.3]: https://yawgatog.com/resources/magic-rules/#R5143
    pub fn begin_at(&mut self, turn: u16, active: Seat, step: TurnStep) {
        assert!(turn >= 1, "turns are numbered from 1");
        assert!(
            !matches!(step, TurnStep::Untap | TurnStep::Cleanup),
            "no priority in the {step:?} step"
        );
        assert!(
            matches!(self.0.pending, Pending::PlayOrDraw { .. }),
            "begin_at on a game already begun"
        );
        self.0.turn.number = turn;
        self.0.turn.active = active;
        self.0.turn.after_extra = None;
        self.0.turn.starting_draw_later = false;
        self.0.turn.starting_player = self.turns_before(active, turn - 1);
        self.0.turn.step = step;
        self.0.turn.priority = active;
        self.0.turn.passes = 0;
        self.0.pending = Pending::None;
        for p in seated_entries(self.0.seated(), &mut self.0.players) {
            p.mulligan = MulliganStatus::Kept;
        }
    }

    /// Skips the start of the game and puts it just before turn `turn` begins, with `active` its
    /// active player and both opening hands kept: the previous turn's cleanup step is over, so the
    /// engine's next call begins the turn, untapping, emptying what lasted "until your next turn"
    /// and triggering what the turn's beginning triggers, as play would (see [CR 514.3]): "Normally, no
    /// player receives priority during the cleanup step". Call it on a new state, before any
    /// decision is answered. Turns alternate from the starting player (see [CR 103.8]).
    ///
    /// [CR 514.3]: https://yawgatog.com/resources/magic-rules/#R5143
    /// [CR 103.8]: https://yawgatog.com/resources/magic-rules/#R1038
    pub fn begin_before_turn(&mut self, turn: u16, active: Seat) {
        assert!(turn >= 1, "turns are numbered from 1");
        assert!(
            matches!(self.0.pending, Pending::PlayOrDraw { .. }),
            "begin_before_turn on a game already begun"
        );
        self.0.turn.starting_player = self.turns_before(active, turn - 1);
        self.0.turn.number = turn - 1;
        // The previous turn's active player, or before the first turn the starting player:
        // the turn begun next is theirs, or the next player's in turn order.
        self.0.turn.active = if turn == 1 {
            active
        } else {
            self.turns_before(active, 1)
        };
        self.0.turn.after_extra = None;
        self.0.turn.starting_draw_later = false;
        self.0.turn.step = TurnStep::Cleanup;
        self.0.turn.priority = self.0.turn.active;
        self.0.turn.passes = 0;
        self.0.turn.cleanup_check = true;
        self.0.pending = Pending::None;
        for p in seated_entries(self.0.seated(), &mut self.0.players) {
            p.mulligan = MulliganStatus::Kept;
        }
    }

    /// The seated player whose turn came `back` turns before `active`'s, when every seated
    /// player has taken one turn in turn order with no extra turns (see [CR 103.1]): "The
    /// game's default turn order begins with the starting player and proceeds clockwise."
    /// Clockwise is ascending seat order, wrapping around.
    ///
    /// [CR 103.1]: https://yawgatog.com/resources/magic-rules/#R1031
    fn turns_before(&self, active: Seat, back: u16) -> Seat {
        let seated = self.0.seated();
        let count = u16::try_from(seated.count()).expect("a seat count fits in u16");
        let back = usize::from(back % count);
        let order = || seated.in_seat_order();
        let at = order()
            .position(|p| p == active)
            .expect("the active player is seated");
        let count = usize::from(count);
        order()
            .nth((at + count - back) % count)
            .expect("a seated player")
    }

    /// Moves the object in `slot` to the top of `zone`. A permanent put onto the battlefield this
    /// way has been there since its controller's turn began, so it is not summoning sick
    /// (see [CR 302.6]).
    ///
    /// In the shared-deck format a card placed into the shared library or graveyard goes into
    /// the shared one and has no owner there, as the zone move leaves it. A card placed out of
    /// one is [`Seat::P0`]'s unless it was claimed first ([`State::claim`]).
    ///
    /// [CR 302.6]: https://yawgatog.com/resources/magic-rules/#R3026
    pub fn place(&mut self, slot: L::Slot, zone: Zone) -> Result<(), Full> {
        self.0
            .move_object(&mut Sink::off(), slot, zone, Place::Top)?;
        if zone == Zone::Battlefield {
            self.0
                .object_mut(slot)
                .flags
                .set(Flag::SummoningSick, false);
        }
        Ok(())
    }

    /// Creates a token of the game-table card `card` on the battlefield, owned and controlled by
    /// `owner` (see [CR 111.2]: "The player who creates a token is its owner"), with face `face` up
    /// and, for a copy made with exceptions, those exceptions as `additions` (see [CR 707.9b]): "The
    /// final set of values for that characteristic becomes part of the copiable values of the
    /// copy." No ability triggers: it
    /// is already there. Like [`Board::place`], it has been there since its controller's turn
    /// began.
    ///
    /// [CR 111.2]: https://yawgatog.com/resources/magic-rules/#R1112
    /// [CR 707.9b]: https://yawgatog.com/resources/magic-rules/#R7079b
    pub fn place_token(
        &mut self,
        owner: Seat,
        card: L::Card,
        face: FaceIx,
        additions: &[Addition<L::Card>],
    ) -> Result<L::Slot, Full> {
        let slot = L::Slot::pool()
            .find(|&slot| self.0.object(slot).zone == Zone::Nowhere)
            .ok_or(Full::here())?;
        let mut values = Copiable::of_card(card);
        for &addition in additions {
            values = values.with_addition(addition)?;
        }
        self.0.ready_token(slot, owner, values)?;
        self.place(slot, Zone::Battlefield)?;
        if face != FaceIx::FRONT {
            self.set_face(slot, face);
        }
        Ok(slot)
    }

    /// Makes `player` the controller of the permanent in `slot` before continuous effects, as if it
    /// had entered the battlefield under their control (see [CR 110.2]): "A permanent's controller is,
    /// by default, the player under whose control it entered the battlefield."
    ///
    /// [CR 110.2]: https://yawgatog.com/resources/magic-rules/#R1102
    pub fn set_controller(&mut self, slot: L::Slot, player: Seat) {
        debug_assert_eq!(self.0.object(slot).zone, Zone::Battlefield);
        self.0.object_mut(slot).base_controller = player;
        self.0.flags.derived_dirty = true;
    }

    /// Whether the permanent in `slot` has been under its controller's control continuously since
    /// their most recent turn began (see [CR 302.6]).
    ///
    /// [CR 302.6]: https://yawgatog.com/resources/magic-rules/#R3026
    pub fn set_sick(&mut self, slot: L::Slot, sick: bool) {
        debug_assert_eq!(self.0.object(slot).zone, Zone::Battlefield);
        self.0.object_mut(slot).flags.set(Flag::SummoningSick, sick);
    }

    /// Attaches the Aura or Equipment in `slot` to the permanent in `to` (see [CR 701.3a]).
    ///
    /// [CR 701.3a]: https://yawgatog.com/resources/magic-rules/#R7013a
    pub fn attach(&mut self, slot: L::Slot, to: L::Slot) {
        debug_assert_eq!(self.0.object(slot).zone, Zone::Battlefield);
        debug_assert_eq!(self.0.object(to).zone, Zone::Battlefield);
        self.0
            .object_mut(slot)
            .set_attachment(Some(crate::object::Attachment::Object(to)));
        self.0.flags.derived_dirty = true;
    }

    /// Marks `damage` on the permanent in `slot` (see [CR 120.3e]).
    ///
    /// [CR 120.3e]: https://yawgatog.com/resources/magic-rules/#R1203e
    pub fn set_damage(&mut self, slot: L::Slot, damage: L::Count) {
        debug_assert_eq!(self.0.object(slot).zone, Zone::Battlefield);
        self.0.object_mut(slot).damage = crate::object::MarkedDamage {
            amount: damage,
            deathtouch: false,
        };
    }

    /// Has the object in `slot` remember `memo` ([`State::remember`]): a permanent, of the spell it
    /// was, as one cast that way would, that its impending cost was paid (see [CR 702.176a]), say; a
    /// card in exile, the permanent that exiled it, as an ability of that permanent exiling it
    /// would have.
    ///
    /// [CR 702.176a]: https://yawgatog.com/resources/magic-rules/#R702176a
    pub fn remember(&mut self, slot: L::Slot, memo: Memo<L>) -> Result<(), Full> {
        self.0.remember(slot, memo)
    }

    /// Gives `player` the emblem of the game-table card `card` (see [CR 114.1]).
    ///
    /// [CR 114.1]: https://yawgatog.com/resources/magic-rules/#R1141
    pub fn add_emblem(&mut self, player: Seat, card: L::Card) -> Result<(), Full> {
        self.0.add_emblem(player, card)
    }

    /// Whether `player` knows the identity of the object in `slot` (architecture §13), as a
    /// look or a reveal would have told them.
    pub fn set_known(&mut self, player: Seat, slot: L::Slot, known: bool) {
        let k = &mut self.0.knowledge[player.index()];
        if known {
            k.insert(slot);
        } else {
            k.remove(slot);
        }
    }

    /// Sets how many counters of a kind a permanent has, such as a planeswalker's loyalty.
    /// [`Full`] if the kind is new to it and the table of counters has no room for the row
    /// ([`crate::counters`]).
    pub fn set_counters(
        &mut self,
        slot: L::Slot,
        kind: CounterKind,
        n: L::Count,
    ) -> Result<(), Full> {
        debug_assert_eq!(self.0.object(slot).zone, Zone::Battlefield);
        // +1/+1 and -1/-1 counters change the layers' power and toughness (see CR 613.4c).
        self.0.flags.derived_dirty = true;
        self.0.set_counters(slot, kind, n)
    }

    /// Turns a double-faced permanent so that the face at `face` is up, as one that entered
    /// transformed has its back face up (see [CR 712.11a]), or turns a permanent face down
    /// ([`FaceIx::DOWN`]), as a manifested one is. Then only its controller knows it (see CR 708.5).
    ///
    /// [CR 712.11a]: https://yawgatog.com/resources/magic-rules/#R71211a
    pub fn set_face(&mut self, slot: L::Slot, face: FaceIx) {
        debug_assert_eq!(self.0.object(slot).zone, Zone::Battlefield);
        self.0.object_mut(slot).face = face;
        if face == FaceIx::DOWN {
            let controller = self.0.object(slot).base_controller;
            for other in self.0.players().without(controller).in_seat_order() {
                self.0.knowledge[other.index()].remove(slot);
            }
        }
        self.0.flags.derived_dirty = true;
    }

    /// Taps or untaps a permanent.
    pub fn set_tapped(&mut self, slot: L::Slot, tapped: bool) {
        debug_assert_eq!(self.0.object(slot).zone, Zone::Battlefield);
        self.0.object_mut(slot).flags.set(Flag::Tapped, tapped);
    }

    /// Whether `tracker` is noted of the permanent in `slot` this turn ([`crate::trackers`]): that
    /// it entered the battlefield, or that a loyalty ability of it was activated (see [CR 606.3]).
    /// Arrange it only in a game with a card that reads the tracker: no other keeps it.
    ///
    /// [CR 606.3]: https://yawgatog.com/resources/magic-rules/#R6063
    pub fn set_tracked(&mut self, slot: L::Slot, tracker: Tracker, on: bool) {
        debug_assert_eq!(self.0.object(slot).zone, Zone::Battlefield);
        self.0.trackers.set(tracker, slot, on);
    }

    /// Sets `player`'s `count` for this turn ([`crate::trackers`]): the spells they cast, the
    /// cards they drew, or those drawn in their draw step. Arrange it only in a game with a
    /// card that reads the count: no other keeps it.
    pub fn set_counted(&mut self, player: Seat, count: Count, n: L::Count) {
        self.0.trackers.set_count(count, player, n);
    }

    /// Trades the identities of two cards, as the deal could have dealt them: which card a
    /// slot holds says nothing until a player knows it (architecture §13).
    pub fn swap_cards(&mut self, a: L::Slot, b: L::Slot) {
        let (card_a, card_b) = (self.0.object(a).card, self.0.object(b).card);
        self.0.object_mut(a).card = card_b;
        self.0.object_mut(b).card = card_a;
    }

    /// Makes the object in `slot` the game-table card `card`, a card of another name and text
    /// as no rules action could: a tool's change, such as swapping a card of a position for a
    /// stand-in. A spell on the
    /// stack becomes a spell of `card`. Abilities of the old card already triggered, activated
    /// or on the stack stay that card's. The layer results are stale until the next refresh.
    pub fn set_card(&mut self, slot: L::Slot, card: L::Card) {
        let was = self.0.object(slot).card;
        self.0.object_mut(slot).card = card;
        for entry in self.0.stack.as_mut_slice() {
            if let StackItem::Spell {
                object,
                card: spell,
                ..
            } = &mut entry.item
                && object.slot == slot
                && *spell == was
            {
                *spell = card;
            }
        }
        self.0.flags.derived_dirty = true;
    }

    /// Ends every entry of the Effects store that a spell or ability of the game-table card
    /// `source` created ([`crate::effects::ContinuousEffect::source`]), as though it had
    /// never resolved.
    ///
    /// A card that is a copy by such an effect is the card it really is again
    /// ([`Memo::Really`]), face up, as it is when it leaves the battlefield.
    pub fn end_effects_from(&mut self, source: L::Card) {
        for slot in self.0.copies_by(source) {
            let o = self.0.object(slot);
            if o.is_token() {
                continue;
            }
            let card = self.0.really_is(slot);
            let o = self.0.object_mut(slot);
            o.card = card;
            o.face = FaceIx::FRONT;
            o.flags.set(Flag::Copy, false);
        }
        let done = self.0.effects.end(|e| e.source != source);
        self.0.settle_ended(done);
    }

    /// Breaks the state on purpose, for the tests of the invariant check
    /// ([`State::check_invariants`]).
    #[doc(hidden)]
    pub fn corrupt(&mut self, slot: L::Slot, how: Corruption) {
        let owner = self.0.object(slot).pile_seat().index();
        match how {
            Corruption::Zone(zone) => self.0.object_mut(slot).zone = zone,
            Corruption::Tapped => {
                self.0.object_mut(slot).flags.set(Flag::Tapped, true);
            }
            Corruption::Unlisted => {
                let list = self.0.pile_of(Seat::ALL[owner]);
                self.0.zones.library.pop(list);
            }
        }
    }

    pub fn set_life(&mut self, player: Seat, life: L::Life) {
        self.0.player_mut(player).life = life;
        self.0.life_changed();
    }

    /// Says the commander in `slot` has been cast from the command zone `casts` times (see
    /// CR 903.8), which sets its commander tax.
    pub fn set_commander_casts(&mut self, slot: L::Slot, casts: u8) {
        self.0.set_commander_casts(slot, casts);
    }

    /// Says the commander in `commander` has dealt `victim` `damage` combat damage over the
    /// game (see CR 903.10a).
    pub fn set_commander_damage(&mut self, victim: Seat, commander: L::Slot, damage: u8) {
        self.0.set_commander_damage(victim, commander, damage);
    }

    /// Puts `pool` in a player's mana pool as its unspent mana (see CR 106.4).
    pub fn set_mana(&mut self, player: Seat, pool: ManaPool<L>) {
        self.0.player_mut(player).mana = pool;
    }

    /// Says a player has played `lands` lands this turn (see CR 305.2).
    pub fn set_lands_played(&mut self, player: Seat, lands: u8) {
        self.0.player_mut(player).lands_played = lands;
    }

    /// Makes the turn the game is in `active`'s, its number and step as they are.
    pub fn set_active(&mut self, active: Seat) {
        self.0.turn.active = active;
    }

    /// Puts the game in `step` of the turn it is in, performing none of the step's
    /// turn-based actions and leaving priority where it is.
    pub fn set_step(&mut self, step: TurnStep) {
        self.0.turn.step = step;
    }

    /// Hands priority to a player, no player having passed since.
    pub fn set_priority(&mut self, player: Seat) {
        self.0.give_priority(player);
    }

    /// Puts a player's library in the given order, top first. `top_first` must hold exactly
    /// the slots of that library: in the shared-deck format, of the shared library, which is
    /// either player's.
    pub fn order_library(&mut self, player: Seat, top_first: &[L::Slot]) {
        let list = self.0.pile_of(player);
        let library = self.0.zones.library.list_mut(list);
        assert_eq!(library.len(), top_first.len(), "not the whole library");
        let distinct: crate::bitboard::Bitboard<L::Slot> = top_first.iter().copied().collect();
        assert_eq!(
            usize::try_from(distinct.count()).expect("a bit count fits in usize"),
            top_first.len(),
            "a slot twice"
        );
        for &slot in top_first {
            assert!(library.contains(&slot), "slot {slot} is not in the library");
        }
        for (i, &slot) in top_first.iter().rev().enumerate() {
            library[i] = slot;
        }
    }

    /// Settles who won the coin flip (see [CR 103.1]) as a record says, rather than as the game's
    /// randomness drew it: "the players determine which one of them will choose who takes the first
    /// turn". Only while the winner's choice to play or draw is open.
    ///
    /// # Panics
    ///
    /// If the choice to play or draw is not open.
    ///
    /// [CR 103.1]: https://yawgatog.com/resources/magic-rules/#R1031
    pub fn set_flip_winner(&mut self, chooser: Seat) {
        assert!(
            matches!(self.0.pending, Pending::PlayOrDraw { .. }),
            "the choice to play or draw is open"
        );
        self.0.pending = Pending::PlayOrDraw { chooser };
    }

    /// Renumbers each library's slots last first ([`Board::renumber_deck_slots`]). For tests.
    ///
    /// # Panics
    ///
    /// If the game has begun: the choice to play or draw is not open.
    #[doc(hidden)]
    pub fn reverse_deck_slots(&mut self) {
        self.renumber_deck_slots(<[L::Slot]>::reverse);
    }

    /// Renumbers each library's slots before the game begins: `order` rearranges the slots of
    /// a library, and the card at each place in it moves to the slot now there. Each card
    /// stays where [`State::new`] put it in its library, and the random streams are untouched,
    /// so the game plays out the same under other slot numbers. Slot numbers are public
    /// handles that say nothing about a card (architecture §13), so a save must replay the
    /// same either way (§14), and so must a scenario. For tests.
    ///
    /// # Panics
    ///
    /// If the game has begun: the choice to play or draw is not open.
    #[doc(hidden)]
    pub fn renumber_deck_slots(&mut self, mut order: impl FnMut(&mut [L::Slot])) {
        assert!(
            matches!(self.0.pending, Pending::PlayOrDraw { .. }) && self.0.turn.number == 0,
            "the game has not begun"
        );
        for player in self.0.zone_owners(Zone::Library).in_seat_order() {
            let list = self.0.pile_of(player);
            let mut cards = PileCards::<L>::default();
            for &slot in self.0.zones.library.list(list) {
                // A card for each slot of the library, in a list as long as a library.
                cards.push_bounded(self.0.object(slot).card);
            }
            order(self.0.zones.library.list_mut(list));
            let library = self.0.zones.library.clone();
            for (&slot, &card) in library.list(list).iter().zip(cards.iter()) {
                self.0.object_mut(slot).card = card;
            }
        }
    }
}
