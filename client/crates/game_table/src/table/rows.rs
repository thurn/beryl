//! Battlefield grouping and the mapping between permanents and ordered row items.

use std::f32::consts::FRAC_1_SQRT_2;

use glam::{Quat, Vec2, Vec3};
use kit_space::arrange::row::{Group, Member, Placed, Tuck};
use vellum_protocol::protocol::{CardType, FaceName, Facing, ObjectId, ObjectView, Side, ZoneName};

use super::Layout;
use super::place::host_slot;
use kit_base::data::Card;
use kit_base::pose::Pose;

mod change;
mod names;
pub use change::RowChange;
pub use names::{NameIds, SameName};

/// The cards that lie under a row's permanents (`place::under`), each with the permanent it
/// lies under: the other cards of a merged permanent and the cards a permanent holds in exile,
/// which peek out to its left, and the Auras and Equipment attached to it, which peek out to
/// its right.
pub struct Beneath<'a> {
    cards: Vec<(ObjectId, &'a ObjectView)>,
}

impl<'a> Beneath<'a> {
    /// The cards of `under` that lie under one of `permanents`, each with the permanent it lies
    /// under.
    pub fn new(under: Vec<&'a ObjectView>, permanents: &[&'a ObjectView]) -> Self {
        let find = |slot: ObjectId| permanents.iter().copied().find(|p| p.slot == slot);
        let cards = under
            .into_iter()
            .filter_map(|card| Some((host_slot(card, find)?, card)))
            .collect();
        Self { cards }
    }

    /// The cards under the permanent in `host` that peek out to its right (`attached`, the
    /// Auras and Equipment on the battlefield) or to its left (the merged and held cards), in
    /// the order the row lists them.
    pub fn of(&self, host: ObjectId, attached: bool) -> impl Iterator<Item = &'a ObjectView> + '_ {
        self.cards
            .iter()
            .filter(move |(holder, card)| {
                *holder == host && (card.zone == ZoneName::Battlefield) == attached
            })
            .map(|(_, card)| *card)
    }

    /// Whether any card lies under the permanent in `host`.
    fn holds(&self, host: ObjectId) -> bool {
        self.cards.iter().any(|(holder, _)| *holder == host)
    }
}

/// A row's cards gathered into groups laid out side by side.
pub enum Groups<'a, 'b> {
    /// Each card a group of its own.
    Single(&'b [&'a ObjectView]),
    /// Each group's cards a run of `cards`, its top card first; `ends` holds where each run
    /// ends.
    Piles {
        cards: Vec<&'a ObjectView>,
        ends: Vec<usize>,
    },
}

impl<'a> Groups<'a, '_> {
    fn len(&self) -> usize {
        match self {
            Groups::Single(cards) => cards.len(),
            Groups::Piles { ends, .. } => ends.len(),
        }
    }

    fn get(&self, index: usize) -> &[&'a ObjectView] {
        match self {
            Groups::Single(cards) => &cards[index..=index],
            Groups::Piles { cards, ends } => {
                let start = index.checked_sub(1).map_or(0, |before| ends[before]);
                &cards[start..ends[index]]
            }
        }
    }
    /// The groups, in order.
    pub fn piles(&self) -> impl Iterator<Item = &[&'a ObjectView]> {
        (0..self.len()).map(|index| self.get(index))
    }

    /// Total number of permanents represented by the group at `index`, summing `ObjectView::count`
    /// with saturating `u64` arithmetic so a lone stacked token still carries its full count.
    pub(super) fn group_copies(&self, index: usize) -> u64 {
        self.get(index)
            .iter()
            .fold(0_u64, |sum, card| sum.saturating_add(card.count))
    }
}

/// A crowded row's cards gathered into one pile (`RowZoom::collapse`): the permanents of
/// `groups`, in row order, the first on top, and under them the cards that `beneath` tucked
/// under one of them, which the pile hides with the rest.
pub fn collapsed<'a, 'b>(
    groups: &Groups<'a, 'b>,
    beneath: Beneath<'a>,
) -> (Groups<'a, 'b>, Beneath<'a>) {
    let mut cards: Vec<&'a ObjectView> = groups.piles().flatten().copied().collect();
    cards.extend(beneath.cards.into_iter().map(|(_, card)| card));
    let ends = vec![cards.len()];
    (Groups::Piles { cards, ends }, Beneath { cards: Vec::new() })
}

/// `cards` gathered into the groups the solver lays out side by side: identical permanents into
/// piles where the row piles them (`stack_slots`), and each other card alone.
pub fn grouped<'a, 'b>(
    (cards, beneath): (&'b [&'a ObjectView], &Beneath<'a>),
    (names, ids, stack_slots): (Option<SameName>, Option<&NameIds<'_>>, Option<&[ObjectId]>),
) -> Groups<'a, 'b> {
    stack_slots
        .filter(|_| cards.len() > 1)
        .map_or(Groups::Single(cards), |stack_slots| {
            // On a short row, rule out singletons before allocating the name index.
            if names.is_none()
                && cards.len() <= 8
                && !cards
                    .iter()
                    .enumerate()
                    .any(|(index, &card)| cards[..index].iter().any(|other| twins(card, other)))
            {
                return Groups::Single(cards);
            }
            piles(
                cards,
                &names.unwrap_or_else(|| SameName::of(cards, ids)),
                beneath,
                stack_slots,
            )
        })
}

impl Groups<'_, '_> {
    /// Describe the row's groups without giving the solver any game objects.
    pub(super) fn solver_groups(
        &self,
        beneath: &Beneath<'_>,
        layout: &Layout,
        side: Side,
        faces: &[(ObjectId, f32)],
    ) -> impl Iterator<Item = Group> {
        self.piles().map(move |pile| {
            let face = pile[0];
            let card_size = Vec2::new(layout.camera.card.width, layout.camera.card.height);
            // Keeping tucks level on compact rows, lands, and a turned region keeps them clear
            // of adjacent rows and of an opponent's step stops above their back row.
            let mut held_step = layout.beneath_step * card_size;
            if face.types.contains(&CardType::Land)
                || layout.region(side).turned()
                || !layout.style.tuck_rise
            {
                held_step.y = 0.0;
            }
            let attached_step = Vec2::new(layout.attachment_peek * card_size.x, 0.0);
            let shares_target =
                layout.groups_attachments() && beneath.of(face.slot, true).next().is_some();
            let tucks = beneath
                .cards
                .iter()
                .enumerate()
                .filter(|(_, (host, _))| *host == face.slot)
                .map(|(key, (_, card))| {
                    let attached = card.zone == ZoneName::Battlefield;
                    Tuck {
                        key,
                        // A tapped Aura or Equipment lies sideways, as wide as a card is tall.
                        width: card_width(card, layout.camera.card),
                        shares_target,
                        step: if attached { attached_step } else { held_step },
                    }
                })
                .collect();
            Group {
                width: card_width(face, layout.camera.card),
                copies: pile.len(),
                gap_class: face.tapped,
                anchor: faces
                    .iter()
                    .find_map(|&(key, x)| (key == face.slot).then_some(x)),
                tucks,
            }
        })
    }
}

impl<'a> Groups<'a, '_> {
    /// Turn an arranged item's centre and layer into its card pose, for cards of `card`'s size.
    /// A permanent lies turned as its own tapped state says, or for a pile as `tapped` says.
    pub(super) fn pose(
        &self,
        beneath: &Beneath<'a>,
        placed: &Placed,
        (y, card, tapped): (f32, Card, Option<bool>),
    ) -> (&'a ObjectView, Pose) {
        let (object, turned) = match placed.member {
            Member::Copy(index) => {
                let object = self.get(placed.group)[index];
                (object, tapped.unwrap_or(object.tapped))
            }
            // A tapped Aura or Equipment lies sideways, at the width `solver_groups` gave it.
            Member::Tuck(index) => (beneath.cards[index].1, beneath.cards[index].1.tapped),
        };
        let rotation = if turned {
            Quat::from_xyzw(0.0, 0.0, -FRAC_1_SQRT_2, FRAC_1_SQRT_2)
        } else {
            Quat::IDENTITY
        };
        let pose = Pose {
            position: Vec3::new(
                placed.centre.x,
                y + placed.centre.y,
                card.layer * placed.layer as f32,
            ),
            rotation,
            ..Pose::default()
        };
        let pose = match placed.member {
            Member::Copy(_) => reposed(object, pose, card),
            Member::Tuck(_) => Pose {
                turn: if tuck_face_up(object) { 0.0 } else { 1.0 },
                ..pose
            },
        };
        (object, pose)
    }
}

fn card_width(object: &ObjectView, card: Card) -> f32 {
    if object.tapped {
        card.height
    } else {
        card.width
    }
}

/// `pose` with what `object`'s own record decides of a permanent's pose in its row and nothing
/// else does: whether it shows its face, and how faded it is (`card`'s phased-out opacity). A
/// step that changes only those (`RowChange::Pose`) gives the card its new pose with this, and
/// lays out nothing else.
pub fn reposed(object: &ObjectView, pose: Pose, card: Card) -> Pose {
    Pose {
        turn: if face_up(object) { 0.0 } else { 1.0 },
        // A phased-out permanent stays where it lay, faded: it is treated as though it does
        // not exist ([CR 702.26b](https://yawgatog.com/resources/magic-rules/#R70226b)).
        opacity: if object.phased_out {
            card.phased_out_opacity
        } else if object.impending {
            card.impending_opacity
        } else {
            1.0
        },
        ..pose
    }
}

/// Whether the viewer sees a card's face: a face-up card whose name they know.
pub(super) fn face_up(object: &ObjectView) -> bool {
    object.facing == Facing::Up && object.name.is_some()
}

/// Whether the viewer sees the face of a card that lies under a permanent: as `face_up`, and
/// also a card held in exile face down whose name the viewer knows. The card hideaway exiles
/// lies under its land face up for the player who looked at it, and as a back for the other,
/// as MTG Arena shows it (UI Conventions, "A card hidden under its land").
fn tuck_face_up(object: &ObjectView) -> bool {
    face_up(object) || (object.zone == ZoneName::Exile && object.name.is_some())
}

/// `cards` with identical permanents gathered into piles, each pile where its first card was.
/// The pile's first card is the one with the lowest slot, which lies on top: the engine offers
/// the lowest slot of interchangeable objects, so what a choice takes leaves from the top.
///
/// Only cards with the same name can be twins, so each card is compared only with the piles of
/// its own name, found through `names`. A row of a thousand different names would otherwise
/// compare every card with every pile.
fn piles<'a, 'b>(
    cards: &'b [&'a ObjectView],
    names: &SameName,
    beneath: &Beneath,
    stack_slots: &[ObjectId],
) -> Groups<'a, 'b> {
    if !names.repeats() {
        return Groups::Single(cards);
    }
    // The index in `cards` of the first card of each card's pile.
    let mut tops: Vec<usize> = (0..cards.len()).collect();
    let plain = |card: &ObjectView| {
        plain(card) && !beneath.holds(card.slot) && stack_slots.binary_search(&card.slot).is_err()
    };
    for (index, &card) in cards.iter().enumerate() {
        if !plain(card) {
            continue;
        }
        // Twins is an equivalence: a card that twins any card of a pile twins its first card,
        // and of the piles of one name at most one takes it.
        let mut earlier = names.before(index);
        while let Some(other) = earlier {
            if plain(cards[other]) && twins(cards[other], card) {
                tops[index] = tops[other];
                break;
            }
            earlier = names.before(other);
        }
    }
    if tops.iter().enumerate().all(|(index, &top)| index == top) {
        return Groups::Single(cards);
    }
    // Each pile's cards as one run, the piles in the order of their first cards: count each
    // pile's cards, then put each card at its pile's next free place.
    let mut ends: Vec<usize> = Vec::with_capacity(cards.len());
    let mut pile_of = vec![0; cards.len()];
    for index in 0..cards.len() {
        if tops[index] == index {
            pile_of[index] = ends.len();
            ends.push(0);
        }
        ends[pile_of[tops[index]]] += 1;
    }
    let mut total = 0;
    for end in &mut ends {
        total += *end;
        *end = total;
    }
    let mut next: Vec<usize> = std::iter::once(0).chain(ends.iter().copied()).collect();
    let mut gathered = cards.to_vec();
    for (index, &card) in cards.iter().enumerate() {
        let pile = pile_of[tops[index]];
        gathered[next[pile]] = card;
        next[pile] += 1;
    }
    let mut start = 0;
    for &end in &ends {
        if end - start > 1 {
            gathered[start..end].sort_by_key(|object| object.slot.0);
        }
        start = end;
    }
    Groups::Piles {
        cards: gathered,
        ends,
    }
}

/// Whether a permanent may share a pile: nothing on it or about it that a pile would hide.
pub(super) fn plain(object: &ObjectView) -> bool {
    face_up(object)
        && object.face != FaceName::Down
        && object.note.as_deref().is_none_or(str::is_empty)
        && !object.doesnt_untap
        && object.named_counters.is_empty()
        && object.counters.is_empty()
        && object.damage == 0
        && object.combat.is_none()
        && object.attached_to.is_none()
        && !object.phased_out
        && object.really.as_deref().is_none_or(str::is_empty)
        && object.chosen.as_deref().is_none_or(str::is_empty)
}

/// Whether two permanents are alike in everything the table shows of them.
pub(super) fn twins(a: &ObjectView, b: &ObjectView) -> bool {
    a.slot != b.slot && a.name.is_some() && same_pile_face(a, b)
}

fn same_pile_face(a: &ObjectView, b: &ObjectView) -> bool {
    a.name == b.name
        // Copies drawn with different art are different to the player.
        && a.printing == b.printing
        && a.token_printing == b.token_printing
        && a.facing == b.facing
        && a.zone == b.zone
        && a.owner == b.owner
        && a.controller == b.controller
        && a.token == b.token
        && a.tapped == b.tapped
        && a.summoning_sick == b.summoning_sick
        && a.types == b.types
        && a.pt == b.pt
        && a.saga_chapters == b.saga_chapters
        && a.class_level() == b.class_level()
}
