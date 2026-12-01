//! Pile counts appear over the hovered library, graveyard or exile. The stack
//! shows its count from four items onward. Labels are laid out when updates
//! arrive so playback only selects and positions them.

use beryl_protocol::protocol::{ObjectId, ObjectView, PlayerView, Side, ZoneName};

use game_table::table::{FIRST_STACK_COUNT, PILE_SLOTS, PileShown, Table, host_slot};
use glam::Vec2;
use kit_scene::{Context, Feature, StateUpdate};
use kit_ui::element::{Element, FloatId, floats};
use kit_ui::layout::{FloatLook, Layer};
use std::convert::Infallible;
mod view;
use view::count_text;

/// The floats that show each pile's count, and the count each shows now.
#[derive(Debug, Default)]
pub struct PileCounts {
    shown: [Option<usize>; PILE_SLOTS + 1],
    /// The pile under the pointer as of the last `write`, whether or not its count shows.
    hovered: Option<usize>,
    /// Each pile's index and a count the scripts to come give it, kept between updates so that
    /// `prepare` allocates nothing once it has grown.
    coming: Vec<(usize, usize)>,
}

/// The pile index and number its label shows.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Inputs {
    pub index: usize,
    pub count: usize,
}

impl Feature for PileCounts {
    const SOURCE: &'static str = file!();

    type State = Self;
    type Message = Infallible;
    type Inputs<'a> = Inputs;
    type ViewKey = Inputs;
    type Command = Infallible;
    type Request = Infallible;

    fn update(
        _: &mut Self,
        message: &Infallible,
        _: &mut Context<'_, Infallible, Infallible>,
    ) -> bool {
        match *message {}
    }

    fn view_key(_: &Self, input: &Inputs) -> Inputs {
        *input
    }

    fn view(_: &Self, input: Inputs) -> Element {
        count_text(input.index, input.count)
    }
}

impl super::FloatFeature for PileCounts {
    fn floats() -> impl Iterator<Item = FloatId> {
        floats::PILE_COUNT
            .into_iter()
            .flatten()
            .chain([floats::STACK_COUNT])
    }
}

/// Prepares the labels for the piles on the table and in the views to come.
pub struct Prepare<'a, Views> {
    pub layer: &'a mut Layer,
    pub table: &'a Table,
    pub views: Views,
}

impl<'a, Views: Iterator<Item = &'a PlayerView>> StateUpdate<PileCounts> for Prepare<'_, Views> {
    type Output = ();

    fn apply(self, state: &mut PileCounts) -> (bool, ()) {
        state.prepare(self);
        (false, ())
    }
}

/// Samples the prepared label for the pile under the pointer.
pub struct Draw<'a> {
    pub layer: &'a mut Layer,
    pub table: &'a Table,
    pub hovered: Option<usize>,
    pub visible: bool,
    pub stack_count: usize,
}

impl StateUpdate<PileCounts> for Draw<'_> {
    type Output = ();

    fn apply(self, state: &mut PileCounts) -> (bool, ()) {
        state.write(self);
        (false, ())
    }
}

impl PileCounts {
    /// Keep the table's own pile counts while a script or mulligan is still showing it.
    fn prepare<'a>(
        &mut self,
        Prepare {
            layer,
            table,
            views,
        }: Prepare<'_, impl Iterator<Item = &'a PlayerView>>,
    ) {
        let coming = &mut self.coming;
        coming.clear();
        let mut depth = 0;
        let mut stack_max = 0;
        for index in 0..PILE_SLOTS {
            let count = table.pile_count(index);
            if count > 0 {
                coming.push((index, count));
            }
        }
        for view in views {
            if let Some(script) = &view.script {
                stack_max = stack_max.max(depth + script.stack_arrivals());
            }
            depth = view.stack_with_resolving().count();
            stack_max = stack_max.max(depth);
            for index in 0..PILE_SLOTS {
                let count = count_in(view, index);
                if count > 0 && !coming.contains(&(index, count)) {
                    coming.push((index, count));
                }
            }
        }
        coming.extend((FIRST_STACK_COUNT..=stack_max).map(|count| (PILE_SLOTS, count)));
        for index in 0..self.shown.len() {
            let id = float(index);
            layer.forget_prepared(id, |key| self.coming.contains(&(index, count_of(key))));
            for &(_, count) in self.coming.iter().filter(|(pile, _)| *pile == index) {
                layer.prepare(id, key_of(count), || {
                    Self::view(self, Inputs { index, count })
                });
            }
        }
    }

    /// Whether the pointer has come onto or left a pile since the last `write`, so that the
    /// next frame shows the count that follows it.
    #[must_use]
    pub fn due(&self, hovered: Option<usize>) -> bool {
        hovered != self.hovered
    }

    fn write(
        &mut self,
        Draw {
            layer,
            table,
            hovered,
            visible,
            stack_count,
        }: Draw<'_>,
    ) {
        self.hovered = hovered;
        for index in 0..PILE_SLOTS {
            let pile = (visible && hovered == Some(index))
                .then(|| table.pile_count_anchor(index, table.data().flat.tooltip.gap))
                .flatten();
            self.show_count(layer, index, pile.as_ref().map(|(count, _)| *count));
            if let Some((_, anchor)) = pile {
                layer.anchor_float(float(index), anchor, FloatLook::default());
            }
        }
        let stack = (visible && stack_count >= FIRST_STACK_COUNT)
            .then(|| table.stack_bounds(stack_count))
            .flatten();
        self.show_count(layer, PILE_SLOTS, stack.map(|_| stack_count));
        if let Some((low, high)) = stack {
            layer.set_float_look(
                floats::STACK_COUNT,
                FloatLook {
                    point: Vec2::new(high.x, low.y - table.data().flat.tooltip.gap),
                    anchor: Vec2::ONE,
                    ..FloatLook::default()
                },
            );
        }
    }

    fn show_count(&mut self, layer: &mut Layer, index: usize, want: Option<usize>) {
        let id = float(index);
        if want != self.shown[index] {
            if !layer.show_prepared(id, want.map(key_of)) {
                debug_assert!(false, "no count {want:?} is prepared for pile {index}");
                layer.float(
                    id,
                    want.map(|count| Self::view(self, Inputs { index, count })),
                );
            }
            self.shown[index] = want;
        }
    }
}

fn float(index: usize) -> FloatId {
    if index == PILE_SLOTS {
        floats::STACK_COUNT
    } else {
        floats::PILE_COUNT[index / 3][index % 3]
    }
}

fn key_of(count: usize) -> u64 {
    count as u64
}

fn count_of(key: u64) -> usize {
    usize::try_from(key).unwrap_or(usize::MAX)
}

/// How many cards `view` has in the pile at `index`.
fn count_in(view: &PlayerView, index: usize) -> usize {
    let (side, zone) = PileShown::of_index(index);
    if side.is_none() != view.shared.is_some() {
        return 0;
    }
    match zone {
        ZoneName::Library | ZoneName::Graveyard => view.ordered_pile(side, zone).len(),
        _ => exiled(view, side).count(),
    }
}

/// The slots of the cards in a player's or the shared pile, bottom first.
#[must_use]
pub fn pile_cards(view: &PlayerView, side: Option<Side>, zone: ZoneName) -> Vec<ObjectId> {
    match zone {
        ZoneName::Library | ZoneName::Graveyard => view.ordered_pile(side, zone).to_vec(),
        _ => exiled(view, side).map(|object| object.slot).collect(),
    }
}

/// The cards in `side`'s exile pile (or the shared exile pile when `side` is `None`) in `view`.
/// A card that lies under the permanent holding it in exile is not in the pile.
fn exiled(view: &PlayerView, side: Option<Side>) -> impl Iterator<Item = &ObjectView> {
    let find = |slot: ObjectId| view.objects.iter().find(|host| host.slot == slot);
    view.objects.iter().filter(move |object| {
        object.zone == ZoneName::Exile
            && side.is_none_or(|side| object.zone_side.unwrap_or(object.owner) == side)
            && host_slot(object, find).is_none()
    })
}
