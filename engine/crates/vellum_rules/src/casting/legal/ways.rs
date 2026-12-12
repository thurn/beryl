//! Casting permissions and other ways a player can cast a card at priority.
//!
//! Implements: CR 702.102a, CR 702.138a, CR 702.81a

use vellum_card::{Governed, PermitStatus, When};
use vellum_kernel::reference::Graveyard;

use crate::bitboard::Bitboard;
use crate::card::{CardDef, CastingOption, Castings, Face, FaceIx, OptionKind};
use crate::continuous::rule_change;
use crate::ids::Seat;
use crate::layout::Layout;
use crate::state::ZoneKey;
use crate::state::{RuleKind, State, Zone};
use crate::table::{Capability, GameTable};

use super::super::costs::{From, option_sets, x_range_start};
use super::super::start;
use super::super::{commander, graveyard, land};
use super::{Situation, copies};

/// How `player` may cast one card now, apart from its face's own options: for free during a
/// resolution, under a flashback permission, under another permission or from their hand,
/// with escape or a printed flashback cost, and for free under a rule change
/// ([`Ways::may_be_free`]).
#[derive(Clone, Copy)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "Each flag describes a separate condition checked when offering a cast"
)]
pub(super) struct Ways {
    /// Without escape, and so with or without the face's own alternative cost: from a hand or
    /// under a permission, or during a resolution.
    pub(super) plain: bool,
    /// With an alternative cost no face lists: free, or flashback's. Then the face's own
    /// alternative costs can't be paid (see CR 118.9a).
    pub(super) alternative: bool,
    /// Generic mana the casting permission adds to this face's cost.
    pub(super) increase: u8,
    /// The casting permission waives the mana cost (see CR 118.9): one of the alternative
    /// costs `alternative` says is paid.
    pub(super) free: bool,
    /// With the escape an effect grants a card in a graveyard ([`Castings::ESCAPE`]).
    pub(super) granted_escape: bool,
    /// With the retrace an effect grants a card in a graveyard
    /// ([`Castings::GRANTED_RETRACE`]).
    pub(super) granted_retrace: bool,
    /// With an escape or flashback cost printed on a face of a card in a graveyard
    /// ([`CastingOption::from_graveyard`]).
    pub(super) printed_graveyard: bool,
    /// A plain cast must use a graveyard permission from the card or a permanent, or, of the
    /// top card of a library, a rule change that lets the caster cast it from there
    /// ([`Ways::permitted`]).
    graveyard: bool,
    /// The back needs a separate permission lookup when the front's permission came
    /// from resolving an Adventure (see [CR 716.3d]).
    ///
    /// [CR 716.3d]: https://yawgatog.com/resources/magic-rules/#R7163d
    pub(super) on_adventure: bool,
    /// Only for this alternative cost, as miracle's or madness's triggered ability offers the
    /// cast ([`super::super::costs::only_sets`]), instead of the plain ways.
    pub(super) only: Option<OptionKind>,
}

impl Ways {
    /// All candidates can share these ways when a cast is part of a resolving effect, or
    /// when priority has no permission or extra way to cast from a graveyard.
    pub(super) fn shared<L: Layout>(s: &State<L>, t: &GameTable, from: From) -> Option<Self> {
        match from {
            From::Resolution { free, only } => Some(Self::plain(free, only)),
            From::Priority | From::PriorityFree => (!s.reaches_elsewhere()
                && !t.can_any(ELSEWHERE)
                && !s.has_command_zone_cards()
                && s.cast_permissions().next().is_none())
            .then(|| Self::plain(false, None)),
        }
    }

    const fn plain(alternative: bool, only: Option<OptionKind>) -> Self {
        Self {
            plain: only.is_none(),
            alternative,
            increase: 0,
            free: false,
            granted_escape: false,
            granted_retrace: false,
            printed_graveyard: false,
            graveyard: false,
            on_adventure: false,
            only,
        }
    }

    pub(super) fn of<L: Layout>(
        s: &State<L>,
        t: &GameTable,
        player: Seat,
        slot: L::Slot,
        from: From,
    ) -> Ways {
        match from {
            From::Resolution { free, only } => Self::plain(free, only),
            From::Priority | From::PriorityFree => {
                let permission = start::permission(s, player, slot, FaceIx::FRONT);
                // CR 702.138a: escape "functions while the card with escape is in a player's
                // graveyard". A card in a shared graveyard is in each player's, so either may
                // cast it ([`State::holds`]).
                let granted_escape = s.reaches_elsewhere()
                    && s.holds(player, slot)
                    && has_granted_escape(s, t, slot);
                // CR 702.81a: "Retrace is a static ability that functions while the card with
                // retrace is in a player's graveyard."
                let granted_retrace = s.reaches_elsewhere()
                    && s.holds(player, slot)
                    && has_granted_retrace(s, t, slot);
                let library_top = permission.is_none()
                    && t.can(Capability::LibraryTop)
                    && s.object(slot).zone() == Zone::Library;
                let (graveyard, printed_graveyard) =
                    if t.can_either(Capability::CastsFromGraveyard, Capability::GraveyardCasts) {
                        graveyard_ways(s, t, player, slot, permission.is_none())
                    } else {
                        (false, false)
                    };
                let foretold = permission.is_some_and(|p| p.terms.status == PermitStatus::Foretold);
                let mut increase = permission.map_or(0, |p| p.terms.increase);
                if s.has_command_zone_cards() && commander::castable(s, player, slot) {
                    let tax = u8::try_from(commander::tax(s, slot)).unwrap_or(u8::MAX);
                    increase = increase.saturating_add(tax);
                }
                Ways {
                    plain: !foretold
                        && (!(granted_escape || granted_retrace || printed_graveyard)
                            || graveyard
                            || permission.is_some()
                            || s.object(slot).zone() == Zone::Hand),
                    alternative: permission.is_some_and(|p| p.terms.is_flashback() || p.terms.free),
                    increase,
                    free: permission.is_some_and(|p| p.terms.free),
                    granted_escape,
                    granted_retrace,
                    printed_graveyard,
                    graveyard: graveyard || library_top,
                    on_adventure: permission.is_some_and(|p| p.terms.on_adventure),
                    only: None,
                }
            }
        }
    }

    /// The permission from resolving the Adventure does not allow the Adventure face.
    #[cold]
    #[inline(never)]
    pub(super) fn back<L: Layout>(self, s: &State<L>, player: Seat, slot: L::Slot) -> Self {
        let permission = start::permission(s, player, slot, FaceIx::BACK);
        let foretold = permission.is_some_and(|p| p.terms.status == PermitStatus::Foretold);
        Self {
            plain: permission.is_some() && !foretold,
            alternative: permission.is_some_and(|p| p.terms.is_flashback() || p.terms.free),
            increase: permission.map_or(0, |p| p.terms.increase),
            free: permission.is_some_and(|p| p.terms.free),
            ..self
        }
    }

    /// Whether any non-plain casting way (granted escape or retrace, printed graveyard, or
    /// only one alternative cost) applies.
    #[inline]
    pub(super) fn has_extra(self) -> bool {
        self.granted_escape | self.granted_retrace | self.printed_graveyard | self.only.is_some()
    }

    /// Whether a way to cast the card from a graveyard that the face or an effect gives
    /// applies: escape, flashback, retrace or disturb.
    #[inline]
    pub(super) fn casts_from_graveyard(self) -> bool {
        self.granted_escape | self.granted_retrace | self.printed_graveyard
    }

    /// Whether the card may be cast only for its foretell cost
    /// ([`super::super::costs::foretold_sets`]), under a foretold card's permission. Only
    /// such a card has neither the plain way nor an extra one, which saves the casts of every
    /// other card a flag to read.
    #[inline]
    pub(super) fn foretold(self) -> bool {
        !self.plain && !self.has_extra()
    }

    /// Whether the plain way may also be taken without paying the mana cost, where a rule
    /// change in force lets the player cast the face so from where the card is
    /// ([`free_by_rule`]), as Omniscience does: the plain way pays no other alternative cost.
    #[inline]
    pub(super) fn may_be_free(self) -> bool {
        self.plain && !self.alternative
    }

    /// Where a cast these ways is from: at priority, free if the permission waives the mana
    /// cost (see CR 118.9).
    #[inline]
    pub(super) fn from(self, from: From) -> From {
        if self.free && from == From::Priority {
            From::PriorityFree
        } else {
            from
        }
    }

    /// Whether a plain cast is allowed by this face or by a permanent's graveyard permission.
    /// A permanent's permission must accept the least value of X the spell can be cast with.
    /// The value chosen later is also held to that permission.
    pub(super) fn permitted<L: Layout>(
        self,
        s: &State<L>,
        t: &GameTable,
        player: Seat,
        slot: L::Slot,
        face: &Face,
        costs: Castings,
    ) -> bool {
        !self.graveyard || graveyard_permits(s, t, player, slot, face, costs)
    }

    /// A card in hand can be cast for dash through its own alternative cost
    /// (see [CR 702.109a]): "You may cast this card by paying [cost] rather than its mana
    /// cost". Dash supplies no permission to cast from another zone.
    ///
    /// [CR 702.109a]: https://yawgatog.com/resources/magic-rules/#R702109a
    ///
    /// The casting options `face` may use and the mana each permission adds to them.
    pub(super) fn option_sets<'a>(
        self,
        face: &'a Face,
        in_own_hand: bool,
        meets_condition: impl Fn(&crate::card::Condition) -> bool + 'a,
    ) -> impl Iterator<Item = (Castings, u8, bool)> + 'a {
        let plain = self.plain.then(|| {
            option_sets::<false>(face, self.alternative, move || in_own_hand, meets_condition)
                .map(move |costs| (costs, self.increase, true))
        });
        plain
            .into_iter()
            .flatten()
            .chain(self.graveyard_sets(face).map(|costs| (costs, 0, false)))
    }

    /// Graveyard ways for this face. A printed escape, flashback, retrace or disturb cost is a
    /// face option; the granted escape cost uses [`Castings::ESCAPE`], and the granted retrace
    /// [`Castings::GRANTED_RETRACE`]. Each can be combined with the face's additional costs.
    ///
    /// Granted retrace pays the face's mana cost, or an alternative cost the face lists, as
    /// the retrace a face prints does (see CR 702.81a): "Casting a spell using its retrace
    /// ability follows the rules for paying additional costs in rules 601.2b and 601.2f-h."
    pub(super) fn graveyard_sets(self, face: &Face) -> impl Iterator<Item = Castings> + '_ {
        let granted = self.granted_escape.then(|| {
            option_sets::<false>(face, true, || false, |_| false).map(Castings::with_escape)
        });
        let retrace = self.granted_retrace.then(|| {
            option_sets::<false>(face, false, || false, |_| false).map(Castings::with_retrace)
        });
        let printed = self
            .printed_graveyard
            .then(|| option_sets::<true>(face, false, || false, |_| false));
        granted
            .into_iter()
            .flatten()
            .chain(retrace.into_iter().flatten())
            .chain(printed.into_iter().flatten())
    }
}

/// The ways a back face that its front's disturb lets be cast from a graveyard is cast: only
/// for the disturb cost, the one way that casts the card transformed (see [CR 702.146a]):
/// "'Disturb [cost]' means 'You may cast this card transformed from your graveyard by paying
/// [cost] rather than its mana cost.'" Out of line: only such a card comes here.
///
/// [CR 702.146a]: https://yawgatog.com/resources/magic-rules/#R702146a
#[cold]
#[inline(never)]
pub(super) fn disturbed(ways: Ways) -> Ways {
    Ways {
        plain: false,
        granted_escape: false,
        granted_retrace: false,
        only: None,
        on_adventure: false,
        ..ways
    }
}

/// Whether a rule change in force for `player` lets them cast `face` of the card in `slot`
/// from where it is without paying its mana cost, as Omniscience's "You may cast spells from
/// your hand without paying their mana costs." does: the filter reads the spell's own
/// characteristics, and "your hand" is the player's own. Out of line: only a game with such a
/// rule comes here ([`Ways::may_be_free`]).
#[cold]
#[inline(never)]
pub(super) fn free_by_rule<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    slot: L::Slot,
    face: &Face,
) -> bool {
    free_by_rule_mode::<L, false>(s, t, player, slot, face)
}

/// Whether an applicable rule gives both the free cost and permission to cast as an instant.
#[cold]
#[inline(never)]
pub(super) fn free_as_instant<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    slot: L::Slot,
    face: &Face,
) -> bool {
    t.can(Capability::AlternativeCostRule) && free_by_rule_mode::<L, true>(s, t, player, slot, face)
}

fn free_by_rule_mode<L: Layout, const AS_INSTANT: bool>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    slot: L::Slot,
    face: &Face,
) -> bool {
    let object = s.object(slot);
    let zone = object.zone();
    let own = zone != Zone::Hand || object.owner() == Some(player);
    let in_force = s
        .rules_for(player)
        .common(t.rules_of(RuleKind::AlternativeCost));
    own && in_force.iter().any(|id| {
        let rule = t.rule(id);
        let Governed::AlternativeCost { spells, from, .. } = rule.what else {
            unreachable!("a rule of kind AlternativeCost");
        };
        (!AS_INSTANT || rule.when == When::AsInstant)
            && from.is_none_or(|from| from == zone)
            && rule_change::accepts(spells, face, 0)
    })
}

/// Whether the card in `slot` is a card in a graveyard that an effect gives escape.
fn has_granted_escape<L: Layout>(s: &State<L>, t: &GameTable, slot: L::Slot) -> bool {
    s.card_in(s.object_ref(slot), Graveyard)
        .is_some_and(|card| s.escape_from(t, card).is_some())
}

/// Whether the card in `slot` is a card in a graveyard that an effect gives retrace now.
fn has_granted_retrace<L: Layout>(s: &State<L>, t: &GameTable, slot: L::Slot) -> bool {
    s.card_in(s.object_ref(slot), Graveyard)
        .is_some_and(|card| s.retrace_from(t, card))
}

/// Notes that the static ability that gives the card in `slot` escape did what it says, as the
/// card is cast for it ([`crate::coverage`]).
#[allow(
    clippy::disallowed_methods,
    reason = "marks the escape ability covered, by its place on the granting permanent's face"
)]
pub(in crate::casting) fn hit_granted_escape<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
) {
    if let Some(card) = s.card_in(s.object_ref(slot), Graveyard)
        && let Some(reach) = s.escape_from(t, card)
    {
        let face = s.definition(reach.source).face(t);
        crate::coverage::hit(&face.abilities[usize::from(reach.ability)]);
    }
}

/// Whether the face's own permission to cast it from its graveyard using the casting option of
/// kind `kind` ("You may cast this card from your graveyard using its blitz ability.") is what
/// a cast for that option relies on; notes the permission as done ([`crate::coverage`]).
pub(in crate::casting) fn uses_self_cast_permission(face: &Face, kind: OptionKind) -> bool {
    let permission = face.abilities.iter().find(|a| {
        a.self_cast_using()
            .is_some_and(|(zone, option)| zone == Zone::Graveyard && option == kind)
    });
    if cfg!(debug_assertions)
        && let Some(ability) = permission
    {
        crate::coverage::hit(ability);
    }
    permission.is_some()
}

/// Which graveyard permissions this card may use: a permanent's permission, a printed
/// alternative cost, or its own static ability. Each requires the caster's graveyard.
#[cold]
#[inline(never)]
fn graveyard_ways<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    slot: L::Slot,
    needs_permission: bool,
) -> (bool, bool) {
    if s.object(slot).zone() != Zone::Graveyard || !s.holds(player, slot) {
        return (false, false);
    }
    let permanent = needs_permission && t.can(Capability::CastsFromGraveyard);
    if !t.can(Capability::GraveyardCasts) {
        return (permanent, false);
    }
    let (cost, self_cast) = printed_graveyard_ways(s, t, slot);
    (permanent || needs_permission && self_cast, cost)
}

#[cold]
#[inline(never)]
fn graveyard_permits<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    slot: L::Slot,
    face: &Face,
    costs: Castings,
) -> bool {
    if s.object(slot).zone() == Zone::Library {
        return library_top_permits(s, t, player, face);
    }
    (t.can(Capability::GraveyardCasts)
        && self_graveyard_permission(s, t, player, slot, face).is_some())
        || (t.can(Capability::CastsFromGraveyard)
            && graveyard::permitter(
                s,
                t,
                player,
                face,
                x_range_start(face, costs, false).unwrap_or(0),
            )
            .is_some())
}

#[allow(
    clippy::disallowed_methods,
    reason = "reads printed permissions on each playable face"
)]
fn printed_graveyard_ways<L: Layout>(s: &State<L>, t: &GameTable, slot: L::Slot) -> (bool, bool) {
    let Some(def) = s.card_def(t, slot) else {
        return (false, false);
    };
    let mut cost = false;
    let mut self_cast = false;
    for face in def.face_ixs().map(|f| def.face(f)).filter(|f| f.playable()) {
        // A permission to cast the card from a graveyard using one of its options is that
        // option's own way to cast it from there, as a printed flashback cost is.
        cost |= face.casting.iter().any(|cost| cost.from_graveyard())
            || (face.abilities.iter()).any(|a| {
                a.self_cast_using()
                    .is_some_and(|(zone, _)| zone == Zone::Graveyard)
            });
        self_cast |= face
            .abilities
            .iter()
            .any(|ability| ability.self_cast_zone() == Some(Zone::Graveyard));
    }
    (cost, self_cast)
}

/// Uses a face's printed graveyard permission before falling back to a permanent's permission.
#[cold]
#[inline(never)]
#[allow(clippy::disallowed_methods, reason = "reads the face being cast")]
pub(in crate::casting) fn use_self_graveyard_permission<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    slot: L::Slot,
    face: FaceIx,
) -> bool {
    if !t.can(Capability::GraveyardCasts) {
        return false;
    }
    let face = s.copiable(slot).turned(t, face).face(t);
    let Some(ability) = self_graveyard_permission(s, t, player, slot, face) else {
        return false;
    };
    if cfg!(debug_assertions) {
        crate::coverage::hit(ability);
    }
    true
}

/// The face's permission to cast its own card from this graveyard. See [CR 113.6b]:
/// "An ability that states which zones it functions in functions only from those zones."
///
/// [CR 113.6b]: https://yawgatog.com/resources/magic-rules/#R1136b
fn self_graveyard_permission<'a, L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    slot: L::Slot,
    face: &'a Face,
) -> Option<&'a vellum_card::Ability> {
    face.abilities.iter().find(|ability| {
        ability.self_cast_zone() == Some(Zone::Graveyard)
            && ability
                .condition()
                .is_none_or(|condition| crate::interpret::holds_for(s, t, slot, player, condition))
    })
}

/// A player announces fuse during casting. [CR 702.102a]: "If a player casts a split card
/// with fuse from their hand, the player may choose to cast both halves of that split card
/// rather than choose one half."
/// The source zone, rather than the way a cast is paid for, determines whether fuse applies.
///
/// [CR 702.102a]: https://yawgatog.com/resources/magic-rules/#R702102a
#[allow(
    clippy::disallowed_methods,
    reason = "fuse is printed on the combined face"
)]
pub(super) fn can_fuse<L: Layout>(
    s: &State<L>,
    def: &CardDef,
    player: Seat,
    slot: L::Slot,
) -> bool {
    def.shape.has_fuse() && {
        let object = s.object(slot);
        object.zone() == Zone::Hand
            && object.owner() == Some(player)
            && matches!(def.face(FaceIx::FUSED).casting, [CastingOption::Fuse])
    }
}

/// The cards `player` can cast at priority: their hand, the cards a permission names, the
/// cards in their graveyard that have escape or a printed flashback cost, while they control a
/// permanent that lets them cast from their graveyard the cards there, and their commanders in
/// the command zone. Only a game with a permission that can
/// apply to a card in a graveyard scans that zone.
#[inline]
pub(super) fn cast_sources<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
) -> Bitboard<L::Slot> {
    let mut cards = s.zone(ZoneKey::Of(player, Zone::Hand));
    for p in s.cast_permissions() {
        if p.terms.player == player
            && p.terms.available(s.turn().number(), || {
                super::super::timing::sorcery_timing(s, player)
            })
        {
            cards.insert(p.card.slot);
        }
    }
    if s.reaches_elsewhere() {
        cards |= granted_escape_sources(s, t, player);
    }
    if t.can_any(ELSEWHERE) {
        cards |= graveyard_sources(s, t, player);
    }
    if s.has_command_zone_cards() {
        cards |= commander::sources(s, player);
    }
    cards
}

/// The capabilities of a game whose players may cast cards from a graveyard or from the top
/// of a library at priority, which [`cast_sources`] and [`Ways::shared`] test in one AND.
const ELSEWHERE: [Capability; 3] = [
    Capability::CastsFromGraveyard,
    Capability::GraveyardCasts,
    Capability::LibraryTop,
];

/// The top card of `player`'s library, if a rule change in force for them lets them cast a
/// face of it from there, as "You may cast creature spells from the top of your library."
/// does (see [CR 601.3]): "A player can begin to cast a spell only if a rule or effect allows
/// that player to cast it". The rule's filter reads the face's own characteristics. Out of
/// line: only a game with such a rule comes here.
///
/// [CR 601.3]: https://yawgatog.com/resources/magic-rules/#R6013
#[cold]
#[inline(never)]
#[allow(
    clippy::disallowed_methods,
    reason = "reads each face the card may be cast as"
)]
fn library_top_source<L: Layout>(s: &State<L>, t: &GameTable, player: Seat) -> Bitboard<L::Slot> {
    let Some(top) = s.library_cards_from_top(player).next() else {
        return Bitboard::EMPTY;
    };
    let castable = copies::castable_def(s, t, top, From::Priority).is_some_and(|def| {
        def.face_ixs()
            .map(|f| def.face(f))
            .any(|face| face.playable() && library_top_permits(s, t, player, face))
    });
    if castable {
        Bitboard::single(top)
    } else {
        Bitboard::EMPTY
    }
}

/// Whether a rule change in force for `player` lets them cast `face` from the top of their
/// library: its filter accepts the spell's own characteristics (see CR 601.3).
#[cold]
#[inline(never)]
fn library_top_permits<L: Layout>(s: &State<L>, t: &GameTable, player: Seat, face: &Face) -> bool {
    s.rules_for(player)
        .common(t.rules_of(RuleKind::CastFromLibraryTop))
        .iter()
        .any(|id| {
            let Governed::CastFromLibraryTop(spells) = t.rule(id).what else {
                unreachable!("a rule of kind CastFromLibraryTop");
            };
            rule_change::accepts(spells, face, 0)
        })
}

/// The cards in `player`'s graveyard that an effect gives escape or retrace.
#[cold]
#[inline(never)]
fn granted_escape_sources<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
) -> Bitboard<L::Slot> {
    s.zone(ZoneKey::Of(player, Zone::Graveyard))
        .filter(|slot| has_granted_escape(s, t, slot) || has_granted_retrace(s, t, slot))
}

/// The cards in `player`'s graveyard that could be cast for their printed escape or
/// flashback cost, their own static ability, or a permanent's permission, and the top card of
/// their library if a rule change lets them cast it.
#[cold]
#[inline(never)]
fn graveyard_sources<L: Layout>(s: &State<L>, t: &GameTable, player: Seat) -> Bitboard<L::Slot> {
    let mut cards = Bitboard::EMPTY;
    if t.can(Capability::CastsFromGraveyard) {
        cards |= graveyard::sources(s, t, player);
    }
    if t.can(Capability::GraveyardCasts) {
        cards |= printed_graveyard_sources(s, t, player);
    }
    if !t.rules_of(RuleKind::CastFromLibraryTop).is_empty() {
        cards |= library_top_source(s, t, player);
    }
    cards
}

#[allow(
    clippy::disallowed_methods,
    reason = "reads the face the card could cast"
)]
fn printed_graveyard_sources<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
) -> Bitboard<L::Slot> {
    s.zone(ZoneKey::Of(player, Zone::Graveyard)).filter(|slot| {
        let (cost, self_cast) = printed_graveyard_ways(s, t, slot);
        cost || self_cast
            && s.card_def(t, slot).is_some_and(|def| {
                def.face_ixs().map(|f| def.face(f)).any(|face| {
                    face.playable() && self_graveyard_permission(s, t, player, slot, face).is_some()
                })
            })
    })
}

/// The cards in `player`'s graveyard that they have permission to play, regardless of timing
/// and costs. This includes spells with a granted or printed casting permission, spells
/// covered by a permanent's unused permission, and lands covered by a land-play rule
/// (see [CR 116.2a]: "To play a land, a player puts that land onto the battlefield from
/// the zone it was in (usually that player's hand)."). The table shows these cards
/// alongside their player's hand. Only the
/// player's own permissions count: a card in a graveyard is cast only where a rule or an
/// effect allows it (see [CR 601.3]): "A player can begin to cast a spell only if a rule or
/// effect allows that player to cast it". Flashback lets its owner cast the card "from your
/// graveyard" (see [CR 702.34a]), and escape "functions while the card with escape is in a
/// player's graveyard" (see [CR 702.138a]).
///
/// [CR 116.2a]: https://yawgatog.com/resources/magic-rules/#R1162a
/// [CR 601.3]: https://yawgatog.com/resources/magic-rules/#R6013
/// [CR 702.34a]: https://yawgatog.com/resources/magic-rules/#R70234a
/// [CR 702.138a]: https://yawgatog.com/resources/magic-rules/#R702138a
#[allow(
    clippy::disallowed_methods,
    reason = "reads each face the card may be cast as"
)]
pub fn castable_from_graveyard<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
) -> Bitboard<L::Slot> {
    let graveyard = s.zone(ZoneKey::Of(player, Zone::Graveyard));
    let mut cards = Bitboard::EMPTY;
    for p in s.cast_permissions() {
        if p.terms.player == player
            && graveyard.contains(p.card.slot)
            && p.terms.available_on(s.turn().number())
        {
            cards.insert(p.card.slot);
        }
    }
    if s.reaches_elsewhere() {
        cards |= granted_escape_sources(s, t, player);
    }
    if t.can(Capability::GraveyardCasts) {
        cards |= printed_graveyard_sources(s, t, player);
    }
    if t.can(Capability::CastsFromGraveyard) {
        cards |= graveyard::sources(s, t, player).filter(|slot| {
            copies::castable_def(s, t, slot, From::Priority).is_some_and(|def| {
                def.face_ixs().any(|f| {
                    let face = def.face(f);
                    face.playable() && graveyard::permitter(s, t, player, face, 0).is_some()
                })
            })
        });
    }
    if !t.rules_of(RuleKind::CantCastFromZone).is_empty() {
        cards = cards.filter(|slot| {
            copies::castable_def(s, t, slot, From::Priority).is_some_and(|def| {
                def.face_ixs().any(|index| {
                    let face = def.face(index);
                    face.playable()
                        && !rule_change::prohibits_cast_from_zone(s, t, player, slot, face)
                })
            })
        });
    }
    if !t.rules_of(RuleKind::PlayLandsFrom).is_empty() {
        cards |= land::rule_lands(s, t, player) & graveyard;
    }
    cards
}

/// At the minimum X, a mana-value discount may still be unavailable (see CR 202.3e).
/// Try larger values only through the last point where a rule can lower the total cost.
#[cold]
#[inline(never)]
pub(super) fn higher_x_is_payable<L: Layout, const TARGETS: bool>(
    s: &State<L>,
    t: &GameTable,
    now: &Situation<L, TARGETS>,
    face: &Face,
    least: u8,
    can_pay: impl Fn(u64) -> bool,
) -> bool {
    if t.rules_of(RuleKind::SpellCost).is_empty() {
        return false;
    }
    let last_drop = now
        .spell_costs
        .get_or_init(|| rule_change::SpellCosts::of(s, t, now.player))
        .last_x_cost_drop(t, face);
    let limited = t.can(Capability::DynamicCastLimit);
    last_drop.is_some_and(|last| {
        (u64::from(least) + 1..=last).any(|x| {
            if (limited && rule_change::prohibits_cast_at_x(s, t, now.player, face, x, &now.probe))
                || !can_pay(x)
            {
                return false;
            }
            if std::mem::size_of::<L::Count>() == 1 && x > u64::from(u8::MAX) {
                now.probe.mark_incomplete();
            }
            true
        })
    })
}
