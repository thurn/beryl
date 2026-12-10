//! `Observation`: a borrowed view of the state for one player, masking what they do not know
//! (architecture §13, decision D9).
//!
//! Implements: none. Projects the game state using the viewer's recorded knowledge.

mod subgames;
#[cfg(test)]
mod tests;

use crate::bitboard::Bitboard;
use crate::filter::{Evaluate, Filter};
use crate::ids::{CardId, Seat, Slot, SlotId};
use crate::layout::{Layout, Queue, Small};
use crate::player_set::PlayerSet;
use crate::rng::SplitMix64;
use crate::state::{
    Derived, Flag, Object, Pending, PendingTrigger, Player, StackEntry, State, Turn, Zone, ZoneKey,
};
use crate::subgame::OuterGame;
use crate::table::GameTable;
use vellum_card::{Ability, Behavior, FaceIx, ObjectAbility, Objects, Words};

/// The state as one player sees it. Slots are public handles; what is hidden is which card
/// sits behind a slot the viewer has not seen. Agents, rollout policies and the UI read the
/// game only through this.
///
/// While a resolution is paused (§7.3) the position shown is not the committed one: the body
/// has run in scratch up to its question (`vellum_engine::view`). The view keeps the committed
/// state as its root, the position search plays on from; `vellum_engine::observe` builds such a
/// view.
#[derive(Clone, Copy)]
pub struct Observation<'a, L: Layout = Small> {
    state: &'a State<L>,
    root: &'a State<L>,
    viewer: Seat,
}

impl<'a, L: Layout> Observation<'a, L> {
    /// The view of a committed state, which is its own root.
    pub fn new(state: &'a State<L>, viewer: Seat) -> Self {
        Self {
            state,
            root: state,
            viewer,
        }
    }

    /// The view of `shown`, the position a paused resolution's question is asked in, whose
    /// committed state is `root`.
    pub fn paused(shown: &'a State<L>, root: &'a State<L>, viewer: Seat) -> Self {
        Self {
            state: shown,
            root,
            viewer,
        }
    }

    /// The ability of the stack entry resolving for a choice that was asked on a scratch
    /// copy. The preview has removed the entry, but it is still on the committed stack.
    pub fn resolving_ability(&self, t: &GameTable) -> Option<&'static Ability> {
        if std::ptr::eq(self.state, self.root) {
            return None;
        }
        self.root.stack().last()?.ability_in(t)
    }

    /// The position shown, for the engine's own reads of public facts about it.
    pub fn shown(&self) -> &'a State<L> {
        self.state
    }

    pub fn viewer(&self) -> Seat {
        self.viewer
    }

    pub fn knows(&self, slot: L::Slot) -> bool {
        self.state.knows(self.viewer, slot)
    }

    /// The game index of the card in a slot, if the viewer knows it.
    pub fn card(&self, slot: L::Slot) -> Option<L::Card> {
        self.knows(slot).then(|| self.state.card(slot))
    }

    /// The card a permanent under a copy effect really is ([`State::really`]), if one does
    /// and the viewer knows it: not a face-down component under a merged permanent's face-up
    /// top that the viewer never saw ([`crate::Memo::FaceDownUnder`]).
    pub fn really(&self, slot: L::Slot) -> Option<L::Card> {
        let card = self.state.really(slot)?;
        self.state
            .knows_card_really_is(self.viewer, slot)
            .then_some(card)
    }

    /// The copiable values of the object in a slot ([`State::copiable`]), if the viewer
    /// knows its card. A merged permanent's other cards are as public as it is
    /// ([`crate::query::Copiable::merged_faces`]).
    pub fn copiable(&self, slot: L::Slot) -> Option<crate::query::Copiable<L>> {
        self.knows(slot).then(|| self.state.copiable(slot))
    }

    /// The object in a slot, with every field that could betray an unknown identity masked:
    /// its card, which only [`Observation::card`] reads, and the face up. Whether a
    /// permanent is face down is public: it is part of its status
    /// (see [CR 110.5](https://yawgatog.com/resources/magic-rules/#R1105)).
    pub fn object(&self, slot: L::Slot) -> Object<L> {
        let mut o = self.state.object(slot).clone();
        if !self.knows(slot) {
            o.card = L::Card::FIRST;
            if o.face != FaceIx::DOWN {
                o.face = FaceIx::FRONT;
            }
        }
        o
    }

    /// The other face of a known card or token whose face is up. This uses the observed
    /// identity so a hidden card's second face cannot reveal what the card is.
    pub fn other_face_name(&self, t: &GameTable, slot: L::Slot) -> Option<&'static str> {
        let card = self.card(slot)?;
        t.def(card).other_face_name(self.state.object(slot).face)
    }

    /// Who controls an object: for a permanent the layer-2 result, otherwise its base
    /// controller (see [CR 109.4](https://yawgatog.com/resources/magic-rules/#R1094)). Public:
    /// control is never hidden. Use [`Observation::controller_or_owner`] for a slot that
    /// may hold an unclaimed shared card.
    pub fn controller(&self, slot: L::Slot) -> Seat {
        self.state.controller(slot)
    }

    /// The public controller of a permanent or spell, or the owner of a card elsewhere.
    /// An unclaimed card in a shared library or graveyard and an empty slot return `None`
    /// (see [`State::controller_or_owner`]).
    #[inline]
    pub fn controller_or_owner(&self, slot: L::Slot) -> Option<Seat> {
        self.state.controller_or_owner(slot)
    }

    pub fn player(&self, player: Seat) -> &'a Player<L> {
        self.state.player(player)
    }

    /// Every player still in the game ([`State::players`]): public, as who has left is.
    #[inline]
    pub fn players(&self) -> PlayerSet {
        self.state.players()
    }

    /// The mulligans `player` has taken that count toward the cards they put on the bottom
    /// ([`State::counted_mulligans`]): public, as every mulligan is.
    pub fn counted_mulligans(&self, player: Seat) -> u8 {
        self.state.counted_mulligans(player)
    }

    pub fn turn(&self) -> &'a Turn {
        self.state.turn()
    }

    /// The player chosen to take the first turn; none while the coin flip's winner chooses.
    /// See [CR 103.1](https://yawgatog.com/resources/magic-rules/#R1031): "the players determine
    /// which one of them will choose who takes the first turn ... The player chosen to take
    /// the first turn is the starting player."
    pub fn starting_player(&self) -> Option<Seat> {
        let choosing = matches!(self.state.pending(), Pending::PlayOrDraw { .. });
        (!choosing).then_some(self.state.turn().starting_player)
    }

    /// The objects in the zone `key` names: public, though the identities may not be.
    pub fn zone(&self, key: ZoneKey) -> Bitboard<L::Slot> {
        self.state.zone(key)
    }

    /// A player's library as slots, bottom first.
    pub fn library(&self, player: Seat) -> &'a [L::Slot] {
        self.state.library(player)
    }

    /// A player's graveyard as slots, bottom first.
    pub fn graveyard(&self, player: Seat) -> &'a [L::Slot] {
        self.state.graveyard(player)
    }

    /// Every card in the command zone, whoever owns it: public, as the zone is (see
    /// CR 400.2).
    pub fn command_zone(&self) -> Bitboard<L::Slot> {
        self.state.command_zone()
    }

    /// Whether the object in `slot` is a commander: public, since every commander starts the
    /// game face up in the command zone ([`State::is_commander`]).
    pub fn is_commander(&self, slot: L::Slot) -> bool {
        self.state.is_commander(slot)
    }

    /// How many times the commander in `slot` has been cast from the command zone
    /// ([`State::casts`]): public, as every cast is.
    pub fn casts(&self, slot: L::Slot) -> u8 {
        self.state.casts(slot)
    }

    /// How much combat damage the commander in `commander` has dealt `victim` over the game
    /// ([`State::commander_damage`]): public, as combat damage is.
    pub fn commander_damage(&self, victim: Seat, commander: L::Slot) -> u8 {
        self.state.commander_damage(victim, commander)
    }

    /// The seats whose zones of kind `zone` are distinct: both in a per-player game, seat 0
    /// alone for a shared library or graveyard ([`State::zone_owners`]).
    pub fn zone_owners(&self, zone: Zone) -> PlayerSet {
        self.state.zone_owners(zone)
    }

    /// Whether the players share a library and a graveyard ([`State::shares_zones`]).
    pub fn shares_zones(&self) -> bool {
        self.state.shares_zones()
    }

    /// Whether the object in `slot` is in one of `player`'s zones, a card in a shared library
    /// or graveyard being in both players' ([`State::holds`]).
    pub fn holds(&self, player: Seat, slot: L::Slot) -> bool {
        self.state.holds(player, slot)
    }

    pub fn battlefield(&self) -> &'a [L::Slot] {
        self.state.battlefield()
    }

    /// A permanent's characteristics after continuous effects, public as the battlefield is
    /// (see [CR 400.2](https://yawgatog.com/resources/magic-rules/#R4002)).
    ///
    /// # Panics
    ///
    /// If `slot` is not on the battlefield.
    pub fn derived(&self, slot: L::Slot) -> &'a Derived<L> {
        self.state.derived(slot)
    }

    /// The ability the permanent in `slot`'s `k`th granted ability
    /// ([`vellum_card::ObjectAbility::Granted`]) is, if it has one ([`State::granted_ability`]):
    /// public as the battlefield is.
    pub fn granted_ability(&self, slot: L::Slot, k: u8) -> Option<crate::object::GrantRef<L>> {
        self.state.granted_ability(slot, k)
    }

    /// The card, face, index and ability that a lent ability
    /// ([`vellum_card::ObjectAbility::Lent`]) of the permanent in `slot` names, if it has it now
    /// ([`State::lent_ability`]): public as the battlefield, exile and graveyards are.
    pub fn lent_ability(
        &self,
        t: &GameTable,
        slot: L::Slot,
        ability: vellum_card::ObjectAbility,
    ) -> Option<(
        L::Card,
        FaceIx,
        vellum_card::AbilityIx,
        &'static vellum_card::Ability,
    )> {
        self.state.lent_ability(t, slot, ability)
    }

    /// The stack, bottom first. This is a public zone (see CR 400.2). A face-down
    /// spell records its public characteristics, and its card is visible through
    /// [`Self::card`] to its controller (see CR 708.5).
    pub fn stack(&self) -> &'a [StackEntry<L>] {
        self.state.stack()
    }

    /// The triggered abilities waiting to be put on the stack. Each names its public source;
    /// [`crate::decision::DecisionKind::TriggerOrder`] options index this list.
    pub fn triggers(&self) -> &'a [PendingTrigger<L>] {
        self.state.triggers()
    }

    /// Whether the object in `slot` passes `filter`, evaluated for the viewer through `words`,
    /// the text changes of the object the filter is printed on ([`Self::words_of`]).
    /// Face-down objects have publicly known characteristics. Other unknown cards have no
    /// visible characteristics to match.
    pub fn matches(&self, t: &GameTable, filter: &Filter, slot: L::Slot, words: &Words) -> bool {
        (self.knows(slot) || self.state.object(slot).face == FaceIx::DOWN)
            && filter.matches(self.state, t, slot, self.viewer, words)
    }

    /// The text changes on the object in `slot` ([`State::words_of`]), which every player
    /// sees: a text-changing effect is public.
    pub fn words_of(&self, slot: L::Slot) -> Words {
        self.state.words_of(slot)
    }

    /// The public word map used by one of the object's abilities.
    pub fn ability_words(&self, slot: L::Slot, ability: ObjectAbility) -> Words {
        self.state.ability_words(slot, ability)
    }

    /// The public word map used by a waiting trigger.
    pub fn trigger_words(&self, trigger: &PendingTrigger<L>) -> Words {
        self.state.words_by(
            trigger.of.source.map(|r| r.slot),
            trigger.words.unwrap_or(crate::state::READ_NOW),
        )
    }

    /// The text changes a spell or ability on the stack reads its text through
    /// ([`State::entry_words`]), which every player sees.
    pub fn entry_words(&self, entry: &crate::state::StackEntry<L>) -> Words {
        self.state.entry_words(entry)
    }

    /// The committed state behind the view, unmasked. Reading it is cheating: only the
    /// omniscient search, which is labeled as cheating wherever a human meets it, does
    /// (architecture §19.1). The information-independence test holds every other agent to the
    /// masked accessors.
    pub fn unmasked_root(&self) -> &'a State<L> {
        self.root
    }

    /// A full committed state consistent with everything the viewer knows there: the root,
    /// with the unknown remainder of each decklist dealt at random into that player's slots
    /// the viewer does not know (architecture §13). Decklists are public (decision D19), so
    /// the remainder is exact. The cards the viewer knows, every public fact and the slot
    /// order of every zone are kept; the game's random streams are reseeded from `rng`, so its
    /// seed does not leak. A paused resolution keeps what it showed the viewer known in the
    /// committed state, so it replays from here to the same question.
    pub fn determinize(&self, t: &GameTable, rng: &mut SplitMix64) -> State<L> {
        self.deal(t, rng, false)
    }

    /// [`Self::determinize`] with every hand shown: only the libraries' unknown cards, and
    /// any other card the viewer does not know outside a hand, are dealt at random. This is
    /// half-cheating, for measuring what seeing the opponent's hand is worth: a hand is a
    /// hidden zone (see [CR 402.3](https://yawgatog.com/resources/magic-rules/#R4023): "A player
    /// may arrange their hand in any convenient fashion and look at it at any time. A
    /// player can't look at the cards in another player's hand but may count those cards
    /// at any time."), and so is a library, whose order no player
    /// knows (see [CR 401.2](https://yawgatog.com/resources/magic-rules/#R4012): "Each library
    /// must be kept in a single face-down pile. Players can't look at or change the order of
    /// cards in a library.").
    pub fn determinize_libraries(&self, t: &GameTable, rng: &mut SplitMix64) -> State<L> {
        self.deal(t, rng, true)
    }

    /// The root with each player's cards the viewer does not know, `shown` ones aside, dealt
    /// at random from the rest of their decklist.
    ///
    /// A card a player picked without revealing it, earlier in the paused resolution
    /// ([`crate::pending::Resolving`], "Hidden picks"), is dealt one the pick's filter
    /// accepts: the viewer knows the slot was picked, and so that it held such a card
    /// (see [CR 101.4a]): "each player must clearly indicate which face-down card they are
    /// choosing." Where the deal put another card there, it trades with the first other slot
    /// of that player's unknown cards, in slot order, whose card passes; the deal's order is
    /// random, so which card that is is too.
    ///
    /// [CR 101.4a]: https://yawgatog.com/resources/magic-rules/#R1014a
    fn deal(&self, t: &GameTable, rng: &mut SplitMix64, show_hands: bool) -> State<L> {
        let mut s = self.root.clone();
        if !s.in_subgame() || !self.redeal_subgames(t, rng, show_hands, &mut s) {
            self.redeal(t, rng, show_hands, &mut s);
        }
        s
    }

    fn redeal(&self, t: &GameTable, rng: &mut SplitMix64, show_hands: bool, s: &mut State<L>) {
        let picks = self.unseen_hidden_picks(t);
        for player in self.root.players().in_seat_order() {
            const IN_GAME: usize = Slot::SHARED_DECK_SLOTS;
            const _: () =
                assert!(Slot::DECK_SLOTS + crate::format::Format::MAX_SIDEBOARD <= IN_GAME);
            debug_assert!(
                t.format().maximum_sideboard() <= crate::format::Format::MAX_SIDEBOARD,
                "Small's determinization buffer fits at most {} sideboard cards",
                crate::format::Format::MAX_SIDEBOARD,
            );
            let mut remainder: L::Queue<L::Card, IN_GAME> = Default::default();
            let slots = || self.root.in_game_card_slots(t, player);
            if self.root.in_subgame() {
                // This deck contains only cards carried into the subgame.
                for slot in slots() {
                    remainder.push_bounded(self.root.card_really_is(slot));
                }
            } else {
                // The sideboard list and every card revealed as it came in are public
                // (architecture decision D19). Only cards in the game are redealt.
                let admitted = self.root.admitted(t, player).map(|(_, card)| card);
                for card in t.deck(player).chain(admitted) {
                    // The queue holds a small game's main deck and all its sideboard cards,
                    // or a shared deck.
                    remainder.push_bounded(card);
                }
            }
            let mut unknown: L::Queue<L::Slot, IN_GAME> = Default::default();
            // A copy can hide the card underneath while its copy effect stays in force.
            // Deal that card into its `Memo::Really`, separately from the slots that
            // can trade their card fields to satisfy a hidden pick.
            let mut hidden_originals: L::Queue<L::Slot, IN_GAME> = Default::default();
            for slot in slots() {
                if (show_hands && self.root.object(slot).zone == Zone::Hand)
                    || self.root.knows_card_really_is(self.viewer, slot)
                {
                    let card = s.card_really_is(slot);
                    let at = remainder
                        .position(card)
                        .expect("a known card not in its deck or among the admitted cards");
                    remainder.remove(at);
                } else if self.root.object(slot).flags.has(Flag::Copy) {
                    hidden_originals.push_bounded(slot);
                } else {
                    unknown.push_bounded(slot);
                }
            }
            rng.shuffle(remainder.as_mut_slice());
            // How a card was cast face down is public evidence of what card it is: one cast
            // for morph has a morph ability, and one cast through Illusionary Mask is a
            // creature card. Choose those unknown cards from the shuffled remainder before
            // filling the unconstrained slots. No assignment reads the card previously in a
            // slot.
            for (position, &slot) in unknown.iter().enumerate() {
                let Some(evidence) = s.face_down_evidence(slot) else {
                    continue;
                };
                let Some(index) = (0..remainder.len()).find(|&i| {
                    if i < position && s.face_down_evidence(unknown.as_slice()[i]).is_some() {
                        return false;
                    }
                    evidence.admits(t.def(remainder.as_slice()[i]))
                }) else {
                    continue;
                };
                remainder.as_mut_slice().swap(position, index);
            }
            for (&slot, &card) in unknown.iter().zip(remainder.iter()) {
                s.object_mut(slot).card = card;
            }
            let dealt = remainder.iter().skip(unknown.len());
            for (&slot, &card) in hidden_originals.iter().zip(dealt) {
                s.deal_card_really_is(slot, card);
            }
            if let Some(picks) = &picks {
                picks.deal(s, t, unknown.as_slice());
            }
        }
        s.reseed(rng.next_u64());
        if let (Some(outer), Some(dealt)) = (self.root.outer.get(), s.outer.get_mut()) {
            Observation::new(outer, self.viewer).redeal(t, rng, show_hands, dealt);
        }
    }

    /// The slots the paused resolution's hidden picks have picked so far, known card or not
    /// ([`crate::state::Resolving::hidden_picks`]). Which slot was picked is public and the
    /// card is not (see [CR 101.4a]): "those cards may remain face down as they're chosen.
    /// However, each player must clearly indicate which face-down card they are choosing."
    ///
    /// [CR 101.4a]: https://yawgatog.com/resources/magic-rules/#R1014a
    pub fn hidden_picks(&self) -> Bitboard<L::Slot> {
        if let Pending::Resolving(r) = self.root.pending() {
            r.hidden_picks().collect()
        } else {
            Bitboard::EMPTY
        }
    }

    /// The hidden picks of the paused resolution whose cards the viewer does not know, and
    /// the filter each passed ([`HiddenPicks`]); none where there are none.
    fn unseen_hidden_picks(&self, t: &GameTable) -> Option<HiddenPicks<L>> {
        let picked = self.hidden_picks();
        let slots: Bitboard<L::Slot> = picked
            .iter()
            .filter(|&slot| !self.root.knows(self.viewer, slot))
            .collect();
        if slots.is_empty() {
            return None;
        }
        // A hidden pick is among the cards of a hand or library each player has, which
        // pass a filter read for the controller of what is resolving (`Malformed::Chosen`).
        let entry = self.root.stack().last()?;
        let ability = entry.ability_in(t).map(Ability::body);
        let Some(Behavior::Data(effect)) = ability else {
            debug_assert!(false, "a hidden pick recorded by a Rust body");
            return None;
        };
        let Some(Objects::InZoneOf { filter, .. }) = effect.hidden_pick() else {
            debug_assert!(false, "a hidden pick recorded by an ability that has none");
            return None;
        };
        Some(HiddenPicks {
            slots,
            filter,
            you: entry.controller(),
            words: self.root.entry_words(entry),
        })
    }
}

/// The slots hidden picks picked that a viewer does not know, and the filter each card
/// picked passed, read for `you` through `words`.
struct HiddenPicks<L: Layout> {
    slots: Bitboard<L::Slot>,
    filter: Filter,
    you: Seat,
    words: Words,
}

impl<L: Layout> HiddenPicks<L> {
    /// Gives each picked slot among `unknown`, the slots of one player dealt at random in
    /// `s`, a card the filter accepts, trading with another of `unknown` that is not picked
    /// ([`Observation::deal`]).
    fn deal(&self, s: &mut State<L>, t: &GameTable, unknown: &[L::Slot]) {
        for &slot in unknown.iter().filter(|&&slot| self.slots.contains(slot)) {
            if self.passes(s, t, slot) {
                continue;
            }
            let dealt = s.object(slot).card;
            let traded = unknown.iter().any(|&other| {
                if self.slots.contains(other) || s.face_down_evidence(other).is_some() {
                    return false;
                }
                let card = s.object(other).card;
                s.object_mut(slot).card = card;
                let passes = self.passes(s, t, slot);
                s.object_mut(slot).card = dealt;
                if passes {
                    s.object_mut(slot).card = card;
                    s.object_mut(other).card = dealt;
                }
                passes
            });
            // The card truly picked is among those dealt, so one passes.
            debug_assert!(traded, "no card the hidden pick's filter accepts");
        }
    }

    fn passes(&self, s: &State<L>, t: &GameTable, slot: L::Slot) -> bool {
        self.filter.matches(s, t, slot, self.you, &self.words)
    }
}

impl<L: Layout> State<L> {
    /// What the way the face-down spell or permanent in `slot` was cast shows of its card,
    /// if it was cast face down at all.
    fn face_down_evidence(&self, slot: L::Slot) -> Option<FaceDownEvidence> {
        let o = self.object(slot);
        if o.face != FaceIx::DOWN {
            return None;
        }
        // A card cast through Illusionary Mask remembers that it turns face up as it is used,
        // and as a permanent it is morphed too, so this is asked first.
        if self.turns_up_when_used(slot) {
            Some(FaceDownEvidence::Creature)
        } else if o.zone == Zone::Stack || self.morphed(slot) {
            Some(FaceDownEvidence::Morph)
        } else {
            None
        }
    }
}

/// What every player knows of a face-down card from how it was cast.
#[derive(Clone, Copy)]
enum FaceDownEvidence {
    /// Cast for its morph ability: the card has one.
    Morph,
    /// Cast face down by an effect that lets only a creature card be cast that way, as
    /// Illusionary Mask's: the card is a creature card.
    Creature,
}

impl FaceDownEvidence {
    /// Whether `def` could be the card behind the evidence.
    fn admits(self, def: &vellum_card::CardDef) -> bool {
        let front = def.front();
        match self {
            Self::Morph => front
                .casting
                .iter()
                .any(|option| matches!(option, vellum_card::CastingOption::Morph(_))),
            Self::Creature => front.types.intersects(vellum_card::Types::CREATURE),
        }
    }
}
