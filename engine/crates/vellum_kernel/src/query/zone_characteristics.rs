//! Characteristics off the battlefield: the continuous effects that reach objects in every
//! zone, and the reads that apply them.
//!
//! Implements: none. Applies the layer changes selected for zones outside the battlefield.
//!
//! Layer results exist only for permanents ([`crate::state::Derived`], one row for each
//! battlefield position). Anywhere else an object's characteristics are computed when they
//! are read: its copiable values, then the continuous effects that reach other zones, in the
//! order they apply (see [CR 613.1]): "The values of an object's characteristics are determined
//! by starting with the actual object. ... Then all applicable continuous effects are
//! applied in a series of layers in the following order". Such effects are rare, so the
//! recompute of the layers lists them, at most [`ELSEWHERE`], beside the layer results, and a
//! game with none pays one test of the list's length for each read.
//!
//! The object's own static ability can also work in its current zone (see [CR 604.2]):
//! "These effects are active ... as long as the object with the ability remains in the
//! appropriate zone". Its type changes apply in layer 4, and its colors in layer 5.
//!
//! An effect reaching other objects is a static ability of a permanent whose affected set is
//! [`vellum_card::Objects::Everywhere`]. The card table admits only those whose parts change
//! card types, subtypes and colors (layers 4 and 5, `vellum_card`'s `Malformed::Everywhere`),
//! which this module applies, or grant escape or retrace to cards in a graveyard, which the
//! casting rules ask of a card there ([`State::escape_from`], [`State::retrace_from`]).
//!
//! [CR 604.2]: https://yawgatog.com/resources/magic-rules/#R6042
//! [CR 613.1]: https://yawgatog.com/resources/magic-rules/#R6131

use vellum_card::definition::Shape;
use vellum_card::{
    Colors, Condition, FaceIx, Filter, Layer, LayerSpec, Modification, Objects, Players, Subtype,
    Supertypes, Types, Zone,
};

use crate::chosen::ChosenValue;
use crate::copiable::Copiable;

use crate::effects::LayerChange;
use crate::ids::Seat;
use crate::layout::{Layout, Queue};
use crate::reference::{CardIn, Graveyard};
use crate::state::State;
use crate::subtypes::GameSubtypes;
use crate::table::{Capability, GameTable};

/// How many effects that reach other zones the list holds in a fixed layout. A fifth is
/// [`crate::fixed::Full`], and the game stalls into a layout whose list grows.
pub const ELSEWHERE: usize = 4;

/// One part of a continuous effect that reaches objects off the battlefield: the part at
/// `part` of the static ability at `ability` of the face of the permanent in `source`. The
/// change it makes is read from the face when it applies ([`State::reach_change`]), so each
/// entry is three bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Reach<L: Layout> {
    /// The permanent with the static ability, whose controller reads its filter
    /// (see [CR 109.5]): "For a static ability, this is the current controller of the object
    /// it's on."
    ///
    /// [CR 109.5]: https://yawgatog.com/resources/magic-rules/#R1095
    pub source: L::Slot,
    /// The ability's index on the face of that permanent.
    pub ability: u8,
    /// The part's index among the ability's modifications.
    pub part: u8,
}

impl<L: Layout> crate::relayout::Relayout for Reach<L> {
    type In<M: Layout> = Reach<M>;

    fn relayout<M: Layout>(&self) -> Reach<M> {
        Reach {
            source: crate::relayout::slot(self.source),
            ability: self.ability,
            part: self.part,
        }
    }
}

/// The list of effects that reach other zones, in the order they apply.
pub(crate) type Reaching<L> = <L as Layout>::Queue<Reach<L>, ELSEWHERE>;

/// The characteristics of an object off the battlefield that continuous effects there may
/// change, as far as the effects applied so far have changed them.
#[derive(Clone, Copy, Debug)]
pub struct SoFar {
    pub types: Types,
    pub supertypes: Supertypes,
    pub subtypes: GameSubtypes,
    pub colors: Colors,
}

impl<L: Layout> State<L> {
    /// Whether the battlefield's layers applied a continuous effect reaching other zones.
    /// Queries use the copiable values and the object's own static abilities when this is
    /// false.
    #[inline]
    pub fn reaches_elsewhere(&self) -> bool {
        !self.elsewhere.is_empty()
    }

    /// Whether the object in `slot` is a card exiled face down, which has no characteristics
    /// (see CR 406.3a): only a game whose cards exile one face down reads it, through
    /// [`Capability::OtherZoneCharacteristics`].
    fn exiled_face_down(&self, slot: L::Slot) -> bool {
        let o = self.object(slot);
        o.face == FaceIx::DOWN && o.zone == Zone::Exile
    }

    /// The effects that reach objects off the battlefield, in the order they apply.
    #[inline]
    pub fn reaching(&self) -> &[Reach<L>] {
        self.elsewhere.as_slice()
    }

    /// The characteristics of the object in `slot`, which is not a permanent, after the
    /// effects that reach other zones: its copiable values, then each effect whose filter
    /// accepts it as the effects before left it, in the order they apply (see [CR 613.7]): "An
    /// effect with an earlier timestamp is applied before an effect with a later timestamp."
    ///
    /// Out of line: a game comes here while an effect reaches outside the battlefield,
    /// or for split cards and cards with their own off-battlefield static abilities.
    ///
    /// [CR 613.7]: https://yawgatog.com/resources/magic-rules/#R6137
    #[cold]
    #[inline(never)]
    pub(crate) fn elsewhere(&self, t: &GameTable, slot: L::Slot) -> SoFar {
        if self.exiled_face_down(slot) {
            return SoFar {
                types: Types::NONE,
                supertypes: Supertypes::NONE,
                subtypes: GameSubtypes::NONE,
                colors: Colors::NONE,
            };
        }
        let what = self.copiable(slot);
        let mut so_far = SoFar {
            types: what.types(t),
            supertypes: what.supertypes(t),
            subtypes: what.subtypes(t),
            colors: what.base_colors(t),
        };
        let self_static = what.facts(t).has_off_battlefield_static();
        if self_static {
            self.apply_self_static_types(t, slot, what, &mut so_far);
        }
        let mut colors_pending = self_static || t.can(Capability::DefinesColor);
        for &reach in self.elsewhere.iter() {
            let (filter, change) = self.reach_change(t, reach);
            if colors_pending && change.layer() >= Layer::Color {
                so_far.colors = self.colors_without_reach(t, slot);
                colors_pending = false;
            }
            // Escape and retrace are abilities, read by `escape_from` and `retrace_from`: no
            // characteristic here.
            if matches!(change, LayerChange::GrantEscape | LayerChange::GrantRetrace) {
                continue;
            }
            let you = self.controller(reach.source);
            // The filter is the source's text, read through the source's words.
            let words = self.words_of(reach.source);
            if crate::filter::passes_so_far(&filter, self, t, slot, you, &words, &so_far) {
                apply(t, &mut so_far, change);
            }
        }
        if colors_pending {
            so_far.colors = self.colors_without_reach(t, slot);
        }
        so_far
    }

    /// Type changes from the card's own text, without effects from the battlefield.
    #[cold]
    #[inline(never)]
    pub(crate) fn types_without_reach(&self, t: &GameTable, slot: L::Slot) -> Types {
        if self.exiled_face_down(slot) {
            return Types::NONE;
        }
        let what = self.copiable(slot);
        let mut types = what.types(t);
        if what.facts(t).has_off_battlefield_static() {
            for part in self_static_parts(what, t) {
                if let Modification::AddTypes(added) = part {
                    types = types.union(added);
                }
            }
        }
        types
    }

    /// Color changes from the card's own text, after its characteristic-defining abilities.
    #[cold]
    #[inline(never)]
    pub(crate) fn colors_without_reach(&self, t: &GameTable, slot: L::Slot) -> Colors {
        let what = self.copiable(slot);
        let mut colors = what.colors(t);
        if what.facts(t).has_off_battlefield_static() {
            let words = self.words_of(slot);
            for part in self_static_parts(what, t) {
                if let Modification::AddColorWords(added) = part {
                    colors = colors.union(added.read(&words));
                }
            }
        }
        colors
    }

    #[cold]
    #[inline(never)]
    pub(crate) fn has_subtype_without_reach(
        &self,
        t: &GameTable,
        slot: L::Slot,
        subtype: Subtype,
    ) -> bool {
        let what = self.copiable(slot);
        if what.facts(t).has_off_battlefield_static() {
            return self
                .elsewhere(t, slot)
                .subtypes
                .contains(t.subtypes(), subtype);
        }
        let o = self.object(slot);
        if matches!(t.def(o.card).shape, Shape::Split { .. }) && o.zone() != Zone::Stack {
            return what.subtypes(t).contains(t.subtypes(), subtype);
        }
        what.face(t)
            .subtypes
            .read(&self.words_of(slot))
            .contains(subtype)
    }

    /// A static ability may state the zones it works in (see [CR 113.6b]): "An ability
    /// that states which zones it functions in functions only from those zones." When
    /// the card is outside the battlefield, apply its own type changes in layer 4
    /// (see [CR 613.1d]): "Layer 4: Type-changing effects are applied."
    ///
    /// [CR 113.6b]: https://yawgatog.com/resources/magic-rules/#R1136b
    /// [CR 613.1d]: https://yawgatog.com/resources/magic-rules/#R6131d
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "this pass applies only the three modifications that can add types and subtypes"
    )]
    fn apply_self_static_types(
        &self,
        t: &GameTable,
        slot: L::Slot,
        what: Copiable<L>,
        so_far: &mut SoFar,
    ) {
        let words = self.words_of(slot);
        for part in self_static_parts(what, t) {
            let change = match part {
                Modification::AddTypes(types) => LayerChange::AddTypes(types),
                Modification::AddSubtypeWord(word) => LayerChange::AddSubtype(word.read(&words)),
                Modification::AddEveryCreatureType => LayerChange::AddEveryCreatureType,
                _ => continue,
            };
            apply(t, so_far, change);
        }
    }
}

/// The parts of the card's own static abilities that apply outside the battlefield.
pub(super) fn self_static_parts<L: Layout>(
    what: Copiable<L>,
    t: &GameTable,
) -> impl Iterator<Item = Modification> {
    what.face(t)
        .abilities
        .iter()
        .filter_map(|ability| {
            let spec = ability
                .layer()
                .filter(|spec| spec.is_off_battlefield_self_static())?;
            crate::coverage::hit(ability);
            Some(spec)
        })
        .flat_map(|spec| spec.modifications.iter().copied())
}

impl<L: Layout> State<L> {
    /// The first effect that gives this graveyard card escape (see [CR 702.138a]):
    /// "Escape represents a static ability that functions while the card with escape is in
    /// a player's graveyard." The filter sees the card after any changes to its types
    /// or colors, since escape is granted in layer 6.
    ///
    /// [CR 702.138a]: https://yawgatog.com/resources/magic-rules/#R702138a
    #[cold]
    #[inline(never)]
    pub fn escape_from(&self, t: &GameTable, card: CardIn<Graveyard, L>) -> Option<Reach<L>> {
        self.granted_from(t, card.slot(), Modification::GrantEscape)
    }

    /// Whether an effect gives this graveyard card retrace now (see [CR 702.81a]): "Retrace is a
    /// static ability that functions while the card with retrace is in a player's graveyard."
    /// The filter sees the card after any changes to its types or colors, since retrace is
    /// granted in layer 6 (see [CR 613.1f]): "Layer 6: Ability-adding effects, keyword counters,
    /// ability-removing effects, and effects that say an object can't have an ability are
    /// applied." The effect's condition, as Six's "During your turn", is read now.
    ///
    /// [CR 702.81a]: https://yawgatog.com/resources/magic-rules/#R70281a
    /// [CR 613.1f]: https://yawgatog.com/resources/magic-rules/#R6131f
    #[cold]
    #[inline(never)]
    pub fn retrace_from(&self, t: &GameTable, card: CardIn<Graveyard, L>) -> bool {
        self.granted_from(t, card.slot(), Modification::GrantRetrace)
            .is_some()
    }

    /// The first effect that grants the card in `slot` the ability `granted` says (escape or
    /// retrace) now. The part's modification is compared as printed, before anything is
    /// resolved, so a game with effects of other kinds reads little. The effect's condition,
    /// the only kind the card table admits on such an effect, asks whose turn it is, of the
    /// controller of the effect's source (see [CR 109.5]): "For a static ability, this is the
    /// current controller of the object it's on."
    ///
    /// [CR 109.5]: https://yawgatog.com/resources/magic-rules/#R1095
    fn granted_from(
        &self,
        t: &GameTable,
        slot: L::Slot,
        granted: Modification,
    ) -> Option<Reach<L>> {
        let mut so_far = None;
        self.elsewhere.iter().copied().find(|&reach| {
            let spec = self.reach_spec(t, reach);
            if spec.modifications[usize::from(reach.part)] != granted {
                return false;
            }
            let you = self.controller(reach.source);
            if let Some(condition) = &spec.condition
                && !self.turn_condition_holds(condition, you)
            {
                return false;
            }
            let Objects::Everywhere(filter) = spec.affected else {
                unreachable!("the layers list only abilities that reach every zone");
            };
            let so_far = *so_far.get_or_insert_with(|| self.elsewhere(t, slot));
            let words = self.words_of(reach.source);
            crate::filter::passes_so_far(&filter, self, t, slot, you, &words, &so_far)
        })
    }

    /// Whether `condition`, which asks only whose turn it is, holds for `you` (see
    /// [CR 102.1]): "The active player is the player whose turn it is."
    ///
    /// [CR 102.1]: https://yawgatog.com/resources/magic-rules/#R1021
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "the card table admits only turn conditions on these effects"
    )]
    fn turn_condition_holds(&self, condition: &Condition, you: Seat) -> bool {
        match condition {
            Condition::TurnOf(Players::You) => self.turn().active() == you,
            Condition::TurnOf(Players::EachOpponent) => self.turn().active() != you,
            Condition::Not(inner) => !self.turn_condition_holds(inner, you),
            _ => unreachable!("the card table admits only a turn condition here"),
        }
    }

    /// The continuous effect of the static ability `reach` names, as its source's face prints it.
    fn reach_spec(&self, t: &GameTable, reach: Reach<L>) -> &'static LayerSpec {
        let ability = &self.definition(reach.source).face(t).abilities[usize::from(reach.ability)];
        let Some(spec) = ability.layer() else {
            unreachable!("the layers list only static abilities with a continuous effect");
        };
        spec
    }

    /// The filter of the effect `reach` names and the change its part makes: the part as the
    /// layers resolve it for the source's controller, the chosen color read from the source.
    fn reach_change(&self, t: &GameTable, reach: Reach<L>) -> (Filter, LayerChange) {
        let spec = self.reach_spec(t, reach);
        let Objects::Everywhere(filter) = spec.affected else {
            unreachable!("the layers list only abilities that reach every zone");
        };
        let modification = spec.modifications[usize::from(reach.part)];
        let you = self.controller(reach.source);
        let words = self.words_of(reach.source);
        let change = LayerChange::resolve(modification, you, &words, || {
            self.chosen_color(reach.source)
        })
        .expect("these changes have no layout-dependent quantities")
        .expect("the card table admits only changes of types and colors, and escape, here");
        (filter, change)
    }

    /// The color chosen as the permanent in `slot` entered (see [CR 105.4]): "If a player is
    /// asked to choose a color, they must choose one of the five colors." None if no color
    /// was chosen for it, as for a permanent that entered without the replacement that asks.
    ///
    /// [CR 105.4]: https://yawgatog.com/resources/magic-rules/#R1054
    #[inline]
    pub fn chosen_color(&self, slot: L::Slot) -> Colors {
        match self.chosen(slot) {
            Some(ChosenValue::Color(colors)) => colors,
            _ => Colors::NONE,
        }
    }
}

/// Applies `change`, a change of layer 4 or 5, to characteristics off the battlefield, as the
/// layers apply it to a permanent.
fn apply(t: &GameTable, so_far: &mut SoFar, change: LayerChange) {
    match change {
        // see CR 613.1d: "Layer 4: Type-changing effects are applied. These include effects that
        // change an object's card type, subtype, and/or supertype."
        LayerChange::AddTypes(types) => so_far.types = so_far.types.union(types),
        LayerChange::AddSupertypes(set) => so_far.supertypes = so_far.supertypes.union(set),
        // see CR 205.1a: "If an object's card type is removed, the subtypes correlated with that
        // card type will remain if they are also the subtypes of a card type the object
        // currently has; otherwise, they are also removed".
        LayerChange::RemoveTypes(types) => {
            so_far.types = so_far.types.minus(types);
            so_far.subtypes = so_far.subtypes.of_types(t.subtypes(), so_far.types);
        }
        LayerChange::SetTypes(types) => {
            so_far.types = types;
            so_far.subtypes = so_far.subtypes.of_types(t.subtypes(), types);
        }
        LayerChange::AddSubtype(subtype) => {
            so_far.subtypes = so_far.subtypes.with(t.subtypes(), subtype);
        }
        // see CR 205.1a: "when an effect sets one or more of an object's subtypes, the new
        // subtype(s) replaces any existing subtypes from the appropriate set".
        LayerChange::SetSubtype(subtype) => {
            let kept = (so_far.subtypes).without_types(t.subtypes(), subtype.card_type());
            so_far.subtypes = kept.with(t.subtypes(), subtype);
        }
        // see CR 205.3d: "An object can’t gain a subtype that doesn’t correspond to one of
        // that object’s types."
        LayerChange::AddEveryCreatureType => {
            if so_far
                .types
                .intersects(Types::CREATURE.union(Types::KINDRED))
            {
                so_far.subtypes = so_far.subtypes.with_every_creature_type();
            }
        }
        // see CR 613.1e: "Layer 5: Color-changing effects are applied."
        LayerChange::SetColors(colors) => so_far.colors = colors,
        LayerChange::AddColors(colors) => so_far.colors = so_far.colors.union(colors),
        LayerChange::Control(_)
        | LayerChange::SetLandTypes(_)
        | LayerChange::AddKeywords(_)
        | LayerChange::Grant(..)
        | LayerChange::LoseAllAbilities
        | LayerChange::LoseAbility(_)
        | LayerChange::DefinedPower(_)
        | LayerChange::SetBasePt(..)
        | LayerChange::ModifyPt(..)
        | LayerChange::SwitchPt
        | LayerChange::Read { .. }
        | LayerChange::DefinedPt(..)
        | LayerChange::AddProtection(_)
        | LayerChange::GrantEscape
        | LayerChange::GrantRetrace
        | LayerChange::Lend { .. } => {
            unreachable!("the card table admits only changes of types and colors here")
        }
    }
}

/// Whether the effects that reach other zones could hold `change`: a change of card types,
/// subtypes or colors, which [`State::elsewhere`] applies, or escape, which
/// [`State::escape_from`] reads. A land type's mana abilities (see CR 305.7) are none of these.
pub fn reaches<L: Layout>(change: LayerChange<L>) -> bool {
    matches!(
        change,
        LayerChange::AddTypes(_)
            | LayerChange::RemoveTypes(_)
            | LayerChange::SetTypes(_)
            | LayerChange::AddSubtype(_)
            | LayerChange::SetSubtype(_)
            | LayerChange::SetColors(_)
            | LayerChange::AddColors(_)
            | LayerChange::GrantEscape
            | LayerChange::GrantRetrace
            | LayerChange::AddEveryCreatureType
    )
}
