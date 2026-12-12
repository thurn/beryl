//! Queries: what the rules ask about an object, answered once.
//!
//! Implements: CR 108.4a, CR 202.3, CR 712.6d
//!
//! A slot holds the game index of a definition and the face that is up. Neither is an answer:
//! a token's definition is no card, a face-down permanent's says nothing of what it is, a
//! copy of a back face has mana value 0, and a controller is a layer result on the
//! battlefield and the owner in a library. So no other crate reads the index: it asks one of
//! these, each named for its rule.
//!
//! [`crate::Observation::card`] is the other door, for a player's view: nothing when the
//! viewer does not know the card.

use vellum_card::definition::Shape;
use vellum_card::{AbilityIx, CardDef, Colors, FaceIx, Keywords, Subtype, Supertypes, Types, Zone};

use crate::bitboard::Bitboard;
use crate::ids::Seat;
use crate::layout::{Layout, UnsignedNumber};
use crate::object::{AbilityMask, CombatRole, Flag};
use crate::reference::Permanent;
use crate::state::{StackEntry, State};
use crate::table::{Capability, GameTable};

pub(crate) mod defined_power;
pub mod zone_characteristics;

pub use crate::copiable::{Copiable, DefinitionKey};

impl<L: Layout> State<L> {
    /// The card that represents the object in `slot`: nothing for a token (see [CR 111.1]): "a marker
    /// used to represent any permanent that isn't represented by a card", which stays one wherever
    /// it goes (see [CR 111.7]) and is never a card (see [CR 111.6]), whatever it copies. Ask this for what
    /// only a card has: the other faces it could be cast or played with, what turning a face-down
    /// permanent face up shows, a place in a decklist.
    ///
    /// It is the rules' answer, with nothing masked: a face-down permanent's is its hidden
    /// card. A card under a copy effect answers what it copied, whose faces it has while it
    /// stays; [`State::card_really_is`] names the card itself. A player's view asks
    /// [`crate::Observation::card`].
    ///
    /// [CR 111.1]: https://yawgatog.com/resources/magic-rules/#R1111
    /// [CR 111.7]: https://yawgatog.com/resources/magic-rules/#R1117
    /// [CR 111.6]: https://yawgatog.com/resources/magic-rules/#R1116
    #[inline]
    pub fn card_behind(&self, slot: L::Slot) -> Option<L::Card> {
        let o = self.object(slot);
        (!o.is_token()).then_some(o.card)
    }

    /// The game index of the card or token in `slot` itself: its definition's, or for a card
    /// under a copy effect the card it really is ([`crate::Memo::Really`]), which it is again
    /// once it leaves the battlefield. For what names an object apart from its values: a
    /// deck's cards, and what a tool or a save calls it.
    #[inline]
    pub fn card_really_is(&self, slot: L::Slot) -> L::Card {
        let o = self.object(slot);
        // One test for an object that is no copy.
        if o.flags.has(Flag::Copy) && !o.is_token() {
            self.really_is(slot)
        } else {
            o.card
        }
    }

    /// The definition of the card that represents the object in `slot`, with every face it may be
    /// cast or played with (see [CR 712.6a]); nothing for a token ([`State::card_behind`]).
    ///
    /// [CR 712.6a]: https://yawgatog.com/resources/magic-rules/#R7126a
    #[inline]
    pub fn card_def(&self, t: &GameTable, slot: L::Slot) -> Option<&'static CardDef> {
        self.card_behind(slot).map(|card| t.def(card))
    }

    /// The name of the card or token definition behind `slot`, whichever face is up or down:
    /// what orders a batch of objects so that no seed decides it (the contract's
    /// `in_game_order`), and what a tool, a save or a test calls an object. It is not the
    /// object's name by the rules, which is [`Copiable::name`], and it is the rules' own
    /// view: a face-down permanent's is its hidden card's, and a card under a copy effect's
    /// the card's it really is ([`State::card_really_is`]).
    #[inline]
    pub fn definition_name(&self, t: &GameTable, slot: L::Slot) -> &'static str {
        t.def(self.card_really_is(slot)).name
    }

    /// The copiable values of the object in `slot` (see CR 707.2): what it is before any other
    /// effect, and what a copy of it would be. Its definition and face are fields of the
    /// object. A split card outside the stack has the values of both halves (see CR 709.4).
    /// Exceptions from copy effects are read behind [`Flag::Copy`].
    #[inline]
    pub fn copiable(&self, slot: L::Slot) -> Copiable<L> {
        let o = self.object(slot);
        let mut values = Copiable::of_object(o);
        if o.zone != Zone::Stack && !o.on_battlefield() {
            values = values.with_other_half();
        }
        if o.flags.has(Flag::Copy) {
            values.with_additions_of(self.copy_effect(slot))
        } else {
            values
        }
    }

    /// Whether the object in `slot` has the card name `name` (from its copiable values).
    #[inline]
    pub fn has_name(&self, t: &GameTable, slot: L::Slot, name: &str) -> bool {
        let o = self.object(slot);
        if o.on_battlefield() && !o.flags.has(Flag::Copy) {
            self.definition(slot).name(t) == name
        } else {
            self.copiable(slot).has_name(t, name)
        }
    }

    /// Whether a copy effect supplies the face in `slot` (see CR 712.6d). A merge uses
    /// the same store for the characteristics of its top component (see CR 731.2a).
    #[inline]
    pub(crate) fn has_copied_face(&self, slot: L::Slot) -> bool {
        self.object(slot).flags.has(Flag::Copy) && !self.copy_effect(slot).has_component_face()
    }

    /// The mana value of the object in `slot` ([CR 202.3]): "The mana value of an object is a
    /// number equal to the total amount of mana in its mana cost, regardless of color." A spell
    /// counts its X ([CR 202.3e]): "X is treated as the number chosen for it while the object is on
    /// the stack."
    ///
    /// Under [CR 712.6d], a nonmodal double-faced permanent with its back face up "has only the
    /// characteristics of its back face. However, its mana value is calculated using the mana cost
    /// of its front face. If a permanent is copying the back face of a nonmodal double-faced
    /// permanent (even if the object representing that copy is itself a double-faced permanent),
    /// the mana value of that permanent is 0." A token with a double-faced card's faces also
    /// copies the back face when it has it up (see [CR 707.8a]). A face-down permanent has no mana
    /// cost (see CR 708.2a), so 0, as is a copy made "except it has no mana cost"
    /// ([`Copiable::lacks_mana_cost`]).
    ///
    /// [CR 202.3]: https://yawgatog.com/resources/magic-rules/#R2023
    /// [CR 202.3e]: https://yawgatog.com/resources/magic-rules/#R2023e
    /// [CR 712.6d]: https://yawgatog.com/resources/magic-rules/#R7126d
    /// [CR 707.8a]: https://yawgatog.com/resources/magic-rules/#R7078a
    #[inline]
    pub fn mana_value(&self, t: &GameTable, slot: L::Slot) -> u64 {
        let o = self.object(slot);
        if o.zone == Zone::Stack
            && let Some(spell) = self.spell(self.object_ref(slot))
            && let Some(entry) = self.spell_entry(spell)
        {
            return spell_mana_value(t, entry);
        }
        if o.flags.has(Flag::Copy) && self.copiable(slot).lacks_mana_cost(t) {
            return 0;
        }
        let definition = t.def(o.card);
        // see CR 709.4b: "A split card’s colors and mana value are determined from its combined
        // mana cost." A spell on the stack used its chosen face above.
        if matches!(definition.shape, Shape::Split { .. })
            && o.zone != Zone::Stack
            && !o.face.is_face_down()
        {
            return definition
                .front()
                .cost
                .total(0)
                .saturating_add(definition.face(FaceIx::BACK).cost.total(0));
        }
        let up = definition.face(o.face);
        if !up.uses_front_mana_value() {
            up.cost.total(0)
        } else if o.is_token() || self.has_copied_face(slot) {
            0
        } else if up.is_melded() {
            self.melded_mana_value(t, slot)
        } else {
            definition.front().cost.total(0)
        }
    }

    /// The mana value of the melded permanent in `slot` (see [CR 713.5c]): "the object represented
    /// by those cards has only the characteristics of the combined back face, and its mana
    /// value is the sum of the mana values of its front faces." Its own card is the one it
    /// really is ([`crate::Memo::Really`]), and the other is under it ([`State::pile`]).
    ///
    /// [CR 713.5c]: https://yawgatog.com/resources/magic-rules/#R7135c
    #[cold]
    #[inline(never)]
    fn melded_mana_value(&self, t: &GameTable, slot: L::Slot) -> u64 {
        let front = |card: L::Card| t.def(card).front().cost.total(0);
        self.pile(slot)
            .fold(front(self.card_really_is(slot)), |sum, card| {
                sum.saturating_add(front(self.object(card).card))
            })
    }

    /// Whether the object in `slot` has the ability at `ability` of its face up: the one
    /// question every reader of an ability asks, whatever kind it is (triggered, activated,
    /// static or mana). A permanent may have lost it to an ability-removing effect
    /// (see [CR 613.1f]): "Layer 6: Ability-adding effects, keyword counters, ability-removing
    /// effects, and effects that say an object can't have an ability are applied." An object
    /// in any other zone has no layer results, and the cards' effects change only
    /// permanents, so it has every ability of its face.
    ///
    /// With no permanent missing an ability, as most games go, one test of a flag
    /// the layers store.
    ///
    /// # Panics
    ///
    /// In debug builds, for a permanent that lost an ability while the layer results are
    /// stale.
    ///
    /// [CR 613.1f]: https://yawgatog.com/resources/magic-rules/#R6131f
    #[inline]
    pub fn has_ability(&self, slot: L::Slot, ability: AbilityIx) -> bool {
        !self.flags.abilities_lost || self.keeps(slot, ability)
    }

    /// Whether some continuous effect in force removes abilities, whether or not it removes
    /// any from a permanent now: the flag the layers store for [`State::has_ability`]. A
    /// reader that asks what an object would have on entering the battlefield
    /// (see [CR 614.12]) need look no further when it is false: "check the characteristics of
    /// the permanent as it would exist on the battlefield, taking into account ...
    /// continuous effects that already exist and would apply to the permanent."
    ///
    /// [CR 614.12]: https://yawgatog.com/resources/magic-rules/#R61412
    #[inline]
    pub fn abilities_may_be_lost(&self) -> bool {
        self.flags.abilities_lost
    }

    /// Whether some permanent is face down (see [CR 708.2]): the flag the layers store as they
    /// look at each permanent's face. A reader that looks for face-down permanents, such as
    /// the special action that turns one face up, need not walk the battlefield when it is
    /// false, as in most games, including those whose cards could manifest one.
    ///
    /// # Panics
    ///
    /// In debug builds, while the layer results are stale.
    ///
    /// [CR 708.2]: https://yawgatog.com/resources/magic-rules/#R7082
    #[inline]
    pub fn any_face_down(&self) -> bool {
        debug_assert!(!self.flags.derived_dirty, "derived read while dirty");
        self.flags.face_down
    }

    /// Whether the object in `slot` has every ability of its face up: [`State::has_ability`]
    /// asked of all of them at once, for a reader whose card table's facts stand for the
    /// whole face, as the mana solver's do.
    #[inline]
    pub fn has_every_ability(&self, slot: L::Slot) -> bool {
        !self.flags.abilities_lost || self.keeps_all(slot)
    }

    /// Whether the permanent in `slot` makes the mana its card table's facts say
    /// ([`crate::table::FaceFacts::mana`]). A [`crate::table::ManaFace::Read`] still reads the
    /// current game state for kinds that depend on linked exile or other permanents.
    /// The permanent has every ability of its face, no intrinsic
    /// mana ability of a basic land type but its face's (see [CR 305.7]), no granted mana
    /// ability (see [CR 613.1f]), and it is no merged permanent with the abilities of cards
    /// under its top card ([`crate::query::Copiable::merged_faces`]). Mana multipliers and
    /// triggered additions change the output of these abilities without changing the answer.
    /// The query tests one flag when no effect removes abilities, changes land types, or grants
    /// a mana ability, and there is no merged permanent.
    ///
    /// [CR 305.7]: https://yawgatog.com/resources/magic-rules/#R3057
    /// [CR 613.1f]: https://yawgatog.com/resources/magic-rules/#R6131f
    #[inline]
    pub fn makes_card_mana(&self, _: &crate::table::GameTable, slot: L::Slot) -> bool {
        !self.flags.mana_changed.any()
            || self
                .battlefield_position(slot)
                .is_none_or(|i| self.makes_card_mana_with(slot, &self.derived[i]))
    }

    /// [`State::makes_card_mana`] when a source scan already has the layer result for `slot`.
    #[inline]
    pub fn makes_card_mana_with(&self, slot: L::Slot, d: &crate::object::Derived<L>) -> bool {
        debug_assert!(!self.flags.derived_dirty, "derived read while dirty");
        !self.flags.mana_changed.any()
            || (d.granted.bits() & self.grants.mana.bits() == 0
                && (!self.flags.mana_changed.printed() || self.keeps_printed_mana(slot, d)))
    }

    /// The intrinsic mana an effect's added basic land types gave the permanent in `slot`,
    /// whose layer result is `d`, when that is the only way its mana differs from what its
    /// card table's facts say ([`State::makes_card_mana_with`]): it has every ability of its
    /// face, no granted mana ability, no changed text and is no merged permanent (see
    /// [CR 305.7]): "If a land gains one or more land types in addition to its own, it keeps
    /// its land types and rules text, and it gains the new land types and mana abilities." An
    /// effect that sets its land types instead removes the abilities of its rules text, which
    /// `d.lost` records, so the answer is `None`.
    ///
    /// [CR 305.7]: https://yawgatog.com/resources/magic-rules/#R3057
    #[inline]
    pub fn added_land_mana(&self, slot: L::Slot, d: &crate::object::Derived<L>) -> Option<u8> {
        debug_assert!(!self.flags.derived_dirty, "derived read while dirty");
        (d.granted.bits() & self.grants.mana.bits() == 0
            && d.lost.is_empty()
            && !self.changes_text()
            && (!self.object(slot).flags.has(Flag::Copy)
                || self.copiable(slot).merged_face(0).is_none()))
        .then(|| d.keywords.intrinsic_mana())
    }

    #[cold]
    #[inline(never)]
    fn keeps_printed_mana(&self, slot: L::Slot, d: &crate::object::Derived<L>) -> bool {
        d.lost.is_empty()
            && d.keywords.intrinsic_mana() == 0
            && (!self.object(slot).flags.has(Flag::Copy)
                || self.copiable(slot).merged_face(0).is_none())
    }

    /// The mana kinds a permanent whose face makes no mana can tap for from its grants,
    /// when they all tap unconditionally for one mana of the same kinds. An effect that
    /// might have added other mana or changed which printed abilities the permanent keeps
    /// leaves the source to the general mana reader.
    #[inline]
    pub fn fixed_mana_granted(&self, d: &crate::object::Derived<L>) -> Option<u8> {
        let kinds = self.grants.fixed_kinds;
        (kinds != 0
            && d.granted.bits() & self.grants.mana.bits() != 0
            && d.lost.is_empty()
            && d.keywords.intrinsic_mana() == 0
            && !self.changes_text())
        .then_some(kinds)
    }

    /// The kinds of mana the intrinsic mana abilities of the basic land types of the object
    /// in `slot` make, a bit per [`vellum_card::ManaColor`] (see [CR 305.6]): "An object with the
    /// land card type and a basic land type has the intrinsic ability “{T}: Add [mana
    /// symbol],” even if the text box doesn't actually contain that text or the object has no
    /// text box." Those of its face it does not write out ([`crate::table::land_mana`]),
    /// unless it has lost all its abilities, with those its effects gave it in layer 4
    /// ([`vellum_card::Keywords::PLAINS_MANA`]). A land whose land types an effect set has
    /// lost all of its face's (see [CR 305.7]): "It loses all abilities generated from its rules
    /// text, its old land types".
    ///
    /// With no effect removing abilities or changing land types, as most games go, those of
    /// its face: the layers store that no row has lost an ability or gained a land type's
    /// mana, so the results are not read.
    ///
    /// [CR 305.6]: https://yawgatog.com/resources/magic-rules/#R3056
    /// [CR 305.7]: https://yawgatog.com/resources/magic-rules/#R3057
    #[inline]
    pub fn intrinsic_mana(&self, t: &crate::table::GameTable, slot: L::Slot) -> u8 {
        let printed = self.definition(slot).facts(t).land_mana;
        if !self.flags.mana_changed.printed() {
            return printed;
        }
        self.changed_intrinsic_mana(t, slot, printed)
    }

    /// [`State::intrinsic_mana`] when some effect removed abilities or changed land types,
    /// `printed` being those of the object's face. Out of line: most games never come here.
    #[cold]
    #[inline(never)]
    fn changed_intrinsic_mana(
        &self,
        t: &crate::table::GameTable,
        slot: L::Slot,
        printed: u8,
    ) -> u8 {
        // see CR 612.1: a text change may make its type line name other basic land types.
        let words = self.words_of(slot);
        let printed = if words.changes_subtypes() {
            crate::table::land_mana(self.definition(slot).face(t), &words)
        } else {
            printed
        };
        match self.battlefield_position(slot) {
            None => printed,
            Some(i) => {
                debug_assert!(!self.flags.derived_dirty, "derived read while dirty");
                let d = self.derived[i];
                let kept = if { d.lost } == L::AbilityMask::ALL {
                    0
                } else {
                    printed
                };
                kept | { d.keywords }.intrinsic_mana()
            }
        }
    }

    /// [`State::has_every_ability`] when some permanent has lost an ability. Out of line:
    /// most games never come here.
    #[cold]
    #[inline(never)]
    fn keeps_all(&self, slot: L::Slot) -> bool {
        self.battlefield_position(slot).is_none_or(|i| {
            debug_assert!(!self.flags.derived_dirty, "derived read while dirty");
            { self.derived[i].lost }.is_empty()
        })
    }

    /// Whether the merged permanent in `slot` has the abilities of the cards under its top
    /// card ([`crate::query::Copiable::merged_faces`]): it has, unless an effect removed all
    /// its abilities (see [CR 613.1f]). An effect that removes one ability names it on the top
    /// card's face, so it removes none of these.
    ///
    /// [CR 613.1f]: https://yawgatog.com/resources/magic-rules/#R6131f
    #[inline]
    pub fn keeps_merged(&self, slot: L::Slot) -> bool {
        !self.flags.abilities_lost
            || self.battlefield_position(slot).is_none_or(|i| {
                debug_assert!(!self.flags.derived_dirty, "derived read while dirty");
                let lost = self.derived[i].lost;
                lost != L::AbilityMask::ALL
            })
    }

    /// [`State::has_ability`] when some permanent has lost an ability. Out of line: most
    /// games never come here.
    #[cold]
    #[inline(never)]
    fn keeps(&self, slot: L::Slot, ability: AbilityIx) -> bool {
        self.battlefield_position(slot).is_none_or(|i| {
            debug_assert!(!self.flags.derived_dirty, "derived read while dirty");
            !{ self.derived[i].lost }.contains(ability)
        })
    }

    /// The base controller of the permanent at position `at` in [`State::battlefield`].
    /// Layers start from this player, and checkpoints save that seat (see [CR 110.2]):
    /// "A permanent's controller is, by default, the player under whose control it
    /// entered the battlefield." Who controls it now is [`State::controller`].
    ///
    /// A slot can also hold a card in the shared library or graveyard, where there may be
    /// no player to return. This query takes a battlefield position, so it only reads permanents.
    ///
    /// ```compile_fail,E0308
    /// use vellum_kernel::{Seat, State};
    ///
    /// fn library_controller(state: &State) -> Seat {
    ///     let slot = state.library(Seat::P0)[0];
    ///     state.base_controller_at(slot)
    /// }
    /// ```
    ///
    /// # Panics
    ///
    /// If `at` is outside the battlefield list.
    ///
    /// [CR 110.2]: https://yawgatog.com/resources/magic-rules/#R1102
    #[inline]
    pub fn base_controller_at(&self, at: usize) -> Seat {
        self.object(self.battlefield()[at]).base_controller
    }

    /// Who controls the object in `slot`: a permanent's controller after continuous effects
    /// (see [CR 110.2]) or the player who put the spell on the stack (see [CR 112.2]):
    /// "A spell's controller is, by default, the player who put it on the stack."
    /// See [CR 601.2a] for casting: "that player becomes its controller". Anywhere else
    /// the object uses its owner ([CR 108.4a]): "If anything asks for the
    /// controller of a card that doesn't have one (because it's not a permanent or spell), use its
    /// owner instead."
    ///
    /// One read off the battlefield: the zone move gives an object back to its owner, and
    /// only becoming a spell or entering the battlefield names another controller
    /// ([`State::become_spell`], [`State::arrive`]). An unclaimed card in a shared library
    /// or graveyard has neither, and an empty slot is no object: a query that may reach
    /// either uses [`State::controller_or_owner`] and says what it wants in their place.
    ///
    /// # Panics
    ///
    /// In debug builds, for a permanent while the layer results are stale, and for an
    /// object off the battlefield with no owner. Release builds return the stored
    /// `Seat::P0` for the latter, which would count the card as player 0's.
    ///
    /// [CR 110.2]: https://yawgatog.com/resources/magic-rules/#R1102
    /// [CR 112.2]: https://yawgatog.com/resources/magic-rules/#R1122
    /// [CR 601.2a]: https://yawgatog.com/resources/magic-rules/#R6012a
    /// [CR 108.4a]: https://yawgatog.com/resources/magic-rules/#R1084a
    #[inline]
    pub fn controller(&self, slot: L::Slot) -> Seat {
        let o = self.object(slot);
        if o.on_battlefield() {
            self.derived(slot).controller
        } else {
            debug_assert!(
                o.owner().is_some(),
                "State::controller of a card with no owner; use State::controller_or_owner"
            );
            o.base_controller
        }
    }

    /// The effective controller of a permanent or spell, or the owner of a card elsewhere
    /// (see [`State::controller`]). Returns `None` for a card with no owner in a shared
    /// library or graveyard, or for an empty slot.
    ///
    /// # Panics
    ///
    /// In debug builds, for a permanent while the layer results are stale.
    #[inline]
    pub fn controller_or_owner(&self, slot: L::Slot) -> Option<Seat> {
        let object = self.object(slot);
        if object.on_battlefield() {
            Some(self.derived(slot).controller)
        } else {
            object.owner().map(|_| object.base_controller)
        }
    }

    /// The power of the object in `slot`: a permanent's after continuous effects (see [CR 613.4]), and
    /// elsewhere its copiable value ([`Copiable::power`]) or what a characteristic-defining
    /// ability defines, which works in every zone ([`crate::query::defined_power`]).
    ///
    /// [CR 613.4]: https://yawgatog.com/resources/magic-rules/#R6134
    #[inline]
    pub fn power(&self, t: &GameTable, slot: L::Slot) -> L::Pt {
        let o = self.object(slot);
        if o.on_battlefield() {
            self.derived(slot).power
        } else {
            self.pt_elsewhere(t, slot).0
        }
    }

    /// The colors of the object in `slot` (see [CR 105.2]): "An object can be one or more of the
    /// five colors, or it can be no color at all." A permanent's are its layer results.
    /// Elsewhere they are those of the face it has there, then the continuous effects that
    /// reach other zones ([`crate::query::zone_characteristics`]), read with one test while there are none.
    ///
    /// [CR 105.2]: https://yawgatog.com/resources/magic-rules/#R1052
    #[inline]
    pub fn colors(&self, t: &GameTable, slot: L::Slot) -> Colors {
        let o = self.object(slot);
        if o.on_battlefield() {
            self.derived(slot).colors
        } else if !self.reaches_elsewhere()
            && t.can_either(
                Capability::OtherZoneCharacteristics,
                Capability::DefinesColor,
            )
        {
            self.colors_without_reach(t, slot)
        } else if !self.reaches_elsewhere() && !o.flags.has(Flag::Copy) {
            self.definition(slot).face(t).colors
        } else if !self.reaches_elsewhere() {
            self.copiable_colors(t, slot)
        } else {
            self.elsewhere(t, slot).colors
        }
    }

    /// The card types of the object in `slot` (see [CR 205.2a]): "The card types are artifact,
    /// battle, conspiracy, creature, dungeon, enchantment, instant, kindred, land, phenomenon,
    /// plane, planeswalker, scheme, sorcery, and vanguard." Read as [`State::colors`] is.
    ///
    /// [CR 205.2a]: https://yawgatog.com/resources/magic-rules/#R2052a
    #[inline]
    pub fn types(&self, t: &GameTable, slot: L::Slot) -> Types {
        let o = self.object(slot);
        if o.on_battlefield() {
            self.derived(slot).types
        } else if !self.reaches_elsewhere() {
            if t.can(Capability::OtherZoneCharacteristics) {
                self.types_without_reach(t, slot)
            } else {
                self.definition(slot).face(t).types
            }
        } else {
            self.elsewhere(t, slot).types
        }
    }

    /// The supertypes of the object in `slot` (see [CR 205.4a]): "An object can have one or more
    /// supertypes." Read as [`State::colors`] is.
    ///
    /// [CR 205.4a]: https://yawgatog.com/resources/magic-rules/#R2054a
    #[inline]
    pub fn supertypes(&self, t: &GameTable, slot: L::Slot) -> Supertypes {
        let o = self.object(slot);
        if o.on_battlefield() {
            self.derived(slot).supertypes
        } else if !self.reaches_elsewhere() {
            if t.can(Capability::OtherZoneCharacteristics) {
                self.copiable(slot).supertypes(t)
            } else {
                self.definition(slot).face(t).supertypes
            }
        } else {
            self.elsewhere(t, slot).supertypes
        }
    }

    /// Whether the object in `slot` has the subtype `subtype` (see [CR 205.3a]): "A card can have
    /// one or more subtypes printed on its type line." Read as [`State::colors`] is.
    ///
    /// [CR 205.3a]: https://yawgatog.com/resources/magic-rules/#R2053a
    #[inline]
    pub fn has_subtype(&self, t: &GameTable, slot: L::Slot, subtype: Subtype) -> bool {
        let o = self.object(slot);
        if o.on_battlefield() {
            self.derived(slot).subtypes.contains(t.subtypes(), subtype)
        } else if !self.reaches_elsewhere() {
            if t.can(Capability::OtherZoneCharacteristics) {
                return self.has_subtype_without_reach(t, slot, subtype);
            }
            let printed = self.definition(slot).face(t).subtypes;
            printed.read(&self.words_of(slot)).contains(subtype)
        } else {
            (self.elsewhere(t, slot).subtypes).contains(t.subtypes(), subtype)
        }
    }

    /// The keyword abilities of the object in `slot` that [`Keywords`] names: a permanent's
    /// after continuous effects (see [CR 613.1f]), and elsewhere those of the face it has there,
    /// which no effect of the cards changes off the battlefield. A split card off the stack has
    /// those of both halves (see CR 709.4c), read only in a game with a split card.
    ///
    /// [CR 613.1f]: https://yawgatog.com/resources/magic-rules/#R6131f
    #[inline]
    pub fn keywords(&self, t: &GameTable, slot: L::Slot) -> Keywords {
        let o = self.object(slot);
        if o.on_battlefield() {
            self.derived(slot).keywords
        } else if t.can(Capability::Split) || o.flags.has(Flag::Copy) {
            self.copiable(slot).keywords(t)
        } else {
            self.definition(slot).face(t).keywords
        }
    }

    /// Whether an effect that gives protection applied in the last run of the layers
    /// ([`crate::event::Replaces::PROTECTION`]), so that a permanent may have protection: the
    /// gate of every test of protection. One AND, with no test of whether the layer results
    /// are current, since protection is read from those results.
    #[inline]
    pub fn may_protect(&self) -> bool {
        self.replacing.protects()
    }

    /// The colors this permanent has protection from (see [CR 702.16a]). While no effect
    /// gives protection, this reads only [`crate::event::Replaces::PROTECTION`].
    ///
    /// [CR 702.16a]: https://yawgatog.com/resources/magic-rules/#R70216a
    #[inline]
    pub fn protection(&self, permanent: Permanent<L>) -> Colors {
        if !self.may_protect() {
            return Colors::NONE;
        }
        self.derived(permanent.slot()).protection
    }

    /// [`State::power`] for toughness.
    #[inline]
    pub fn toughness(&self, t: &GameTable, slot: L::Slot) -> L::Pt {
        let o = self.object(slot);
        if o.on_battlefield() {
            self.derived(slot).toughness
        } else {
            self.pt_elsewhere(t, slot).1
        }
    }

    /// The objects another record of the state names, which are never interchangeable
    /// with a twin (architecture §7.2). [`State::signature`] compares what the state holds
    /// about an object itself; this is what it holds about something else that refers to
    /// the object, so that two objects alike in themselves lead to different games:
    ///
    /// - a stack entry names its spell's card or its ability's source, its targets
    ///   (see [CR 601.2c]: "The player
    ///   announces their choice of an appropriate object or player for each target the
    ///   spell requires."), and the object a triggered ability triggered on. An
    ///   ability's source is named though the ability exists apart from it: it can be its
    ///   own target, chosen before its costs are paid
    ///   (see [CR 602.2b]: "The remainder
    ///   of the process for activating an ability is identical to the process for casting
    ///   a spell listed in rules 601.2b-i"), so a land sacrificed to destroy target land
    ///   does nothing aimed at itself and destroys its twin aimed at that;
    /// - an ability that has triggered and waits to be put on the stack, or a delayed one,
    ///   names its source and that object
    ///   (see [CR 603.7c]: "A delayed
    ///   triggered ability that refers to a particular object still affects it even if the
    ///   object changes characteristics.");
    /// - a permanent names what it is attached to
    ///   (see [CR 701.3]), the planeswalker
    ///   it attacks and the attacker it blocks
    ///   (see [CR 509.1g]);
    /// - an entry of a store about one object names another, as a card in exile remembers
    ///   what exiled it (see [CR 610.3],
    ///   see [CR 607.2a]): the store says
    ///   which itself (`Store::names`).
    ///
    /// Every field and store that holds a slot is either about that slot's object, and
    /// then part of its signature, or one of these. A new one that refers to an object
    /// joins the walk here or its store's answer. The zones' orders, what each player
    /// knows and the open question of a machine step are no part of it: the first two are
    /// about the object, and the question names what it asks about, never a candidate
    /// still to choose.
    ///
    /// By slot, whichever object the record meant: one that outlived its object keeps
    /// apart two objects that might have been one candidate, and merges none that are not
    /// alike.
    ///
    /// [CR 601.2c]: https://yawgatog.com/resources/magic-rules/#R6012c
    /// [CR 602.2b]: https://yawgatog.com/resources/magic-rules/#R6022b
    /// [CR 603.7c]: https://yawgatog.com/resources/magic-rules/#R6037c
    /// [CR 701.3]: https://yawgatog.com/resources/magic-rules/#R7013
    /// [CR 509.1g]: https://yawgatog.com/resources/magic-rules/#R5091g
    /// [CR 610.3]: https://yawgatog.com/resources/magic-rules/#R6103
    /// [CR 607.2a]: https://yawgatog.com/resources/magic-rules/#R6072a
    pub fn named(&self) -> Bitboard<L::Slot> {
        self.named_apart_from_waiting_triggers() | self.named_by_waiting_triggers()
    }

    /// [`State::named`] without what the abilities waiting to be put on the stack name:
    /// for the rule that compares those abilities with one another, to which each one's
    /// own source would otherwise never be like another's.
    pub fn named_apart_from_waiting_triggers(&self) -> Bitboard<L::Slot> {
        let mut named = self.store_names() | self.named_by_stack();
        // A set, built the same in any order. Only a permanent is attached or in combat
        // (the invariants hold an object off the battlefield to neither).
        for &slot in self.battlefield() {
            let o = self.object(slot);
            if let Some(host) = o.attached_to {
                named.insert(host);
            }
            if !matches!(o.combat, CombatRole::None) {
                for other in o.combat.names() {
                    named.insert(other);
                }
            }
        }
        named
    }
}

/// Mana value from a spell's chosen face and X, even when the entry is a snapshot.
/// See CR 202.3e: "X is treated as the number chosen for it while the object is on the stack."
#[must_use]
#[inline]
pub fn spell_mana_value<L: Layout>(table: &GameTable, entry: &StackEntry<L>) -> u64 {
    let def = table.def(entry.card());
    let x = entry.x.to_u64();
    if entry.face() == FaceIx::FRONT {
        def.front().cost.total(x)
    } else {
        other_face_mana_value(def, entry.face(), x)
    }
}

/// [`spell_mana_value`] of a spell with a face other than its front up. See [CR 712.6b]: a
/// nonmodal double-faced card cast transformed "will have its back face up and have only the
/// characteristics of its back face. Its mana value is calculated using the mana cost of its
/// front face." Out of line: most spells have their front face up.
///
/// [CR 712.6b]: https://yawgatog.com/resources/magic-rules/#R7126b
#[cold]
#[inline(never)]
fn other_face_mana_value(def: &CardDef, face: FaceIx, x: u64) -> u64 {
    let up = def.face(face);
    if up.uses_front_mana_value() {
        def.front().cost.total(x)
    } else {
        up.cost.total(x)
    }
}
