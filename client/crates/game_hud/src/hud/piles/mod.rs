//! Pile counts appear over the hovered library, graveyard or exile. A count is a
//! float of the flat layer (`floats::PILE_COUNT`; docs/vellum-3d.md, "Floats"). It
//! shows only while the pointer is over the pile, at once, as a tooltip naming
//! the zone and the count ("Graveyard · 5"). The tooltip is centred over the
//! middle of the viewer's pile on desktop, above its top edge on phone, and
//! under the foot of the opponent's. An empty pile shows none. The stack shows
//! its count from four items onward.
//!
//! A pile's count changes as the table takes the view a script leads to. Every
//! count the scripts to come will show is laid out ahead, as each update arrives
//! (`PileCounts::prepare`), so that a frame only chooses which laid-out element
//! each float shows and sets its look, and allocates nothing.

use vellum_protocol::protocol::{ObjectId, ObjectView, PlayerView, Side, ZoneName};

use game_play::hud::counts::{Count, CountChange, Counts};
use game_table::table::{FIRST_STACK_COUNT, PILE_SLOTS, PileShown, Table, host_slot};
use game_table::words::Words;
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
    shown: [Option<u64>; PILE_SLOTS + 1],
    /// The pile under the pointer as of the last `write`, whether or not its count shows.
    hovered: Option<usize>,
    /// Each pile's index and a count the scripts to come give it, kept between updates so that
    /// `prepare` allocates nothing once it has grown.
    coming: Vec<(usize, u64)>,
}

/// The pile index and number its label shows.
#[derive(Clone, Copy)]
pub struct Inputs<'a> {
    pub index: usize,
    pub count: u64,
    /// Names the pile in the label.
    pub words: &'a Words,
}

/// What decides whether a label is drawn again: the pile and its count.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Key {
    index: usize,
    count: u64,
}

impl Feature for PileCounts {
    const SOURCE: &'static str = file!();

    type State = Self;
    type Message = Infallible;
    type Inputs<'a> = Inputs<'a>;
    type ViewKey = Key;
    type Command = Infallible;
    type Request = Infallible;

    fn update(
        _: &mut Self,
        message: &Infallible,
        _: &mut Context<'_, Infallible, Infallible>,
    ) -> bool {
        match *message {}
    }

    fn view_key(_: &Self, input: &Inputs<'_>) -> Key {
        Key {
            index: input.index,
            count: input.count,
        }
    }

    fn view(_: &Self, input: Inputs<'_>) -> Element {
        count_text(input.index, input.count, input.words)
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
pub struct Prepare<'a, Views, Coming> {
    pub layer: &'a mut Layer,
    pub table: &'a Table,
    pub counts: &'a Counts,
    pub coming: Coming,
    pub views: Views,
    pub words: &'a Words,
}

impl<'a, Views, Coming> StateUpdate<PileCounts> for Prepare<'a, Views, Coming>
where
    Views: Iterator<Item = &'a PlayerView>,
    Coming: Iterator<Item = (&'a [CountChange], &'a Counts)>,
{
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
    pub stack_count: u64,
    pub stack_items: usize,
    pub words: &'a Words,
}

impl StateUpdate<PileCounts> for Draw<'_> {
    type Output = ();

    fn apply(self, state: &mut PileCounts) -> (bool, ()) {
        state.write(self);
        (false, ())
    }
}

impl PileCounts {
    /// Lays out ahead, in `layer`, each count that `views`, the view the table shows and
    /// those the scripts to come lead to, give a pile, and each count `table` holds now,
    /// and forgets those laid out before that none of them gives. The client calls it as
    /// each update arrives.
    ///
    /// The table's own counts are kept because the table can still be playing an earlier
    /// script when the update arrives: a pile whose top card a box of the flat layer shows
    /// has no count, and once the box lets the card go, the pile shows the count the table
    /// holds, which no view still to come may give. The opening hand's boxes do this during
    /// a mulligan, while the table still holds the whole library.
    fn prepare<'a>(
        &mut self,
        Prepare {
            layer,
            table,
            counts,
            coming: count_steps,
            views,
            words,
        }: Prepare<
            'a,
            impl Iterator<Item = &'a PlayerView>,
            impl Iterator<Item = (&'a [CountChange], &'a Counts)>,
        >,
    ) {
        let coming = &mut self.coming;
        coming.clear();
        push_stack(coming, counts.stack);
        for (changes, rest) in count_steps {
            for change in changes {
                if let Count::Stack(depth, _) = change.count {
                    push_stack(coming, depth);
                }
            }
            push_stack(coming, rest.stack);
        }
        for index in 0..PILE_SLOTS {
            let count = table.pile_count(index) as u64;
            if count > 0 {
                coming.push((index, count));
            }
        }
        // The first script starts from the stack the table shows now, not from an empty one, so
        // the counts its arrivals pass through (the stack grows by one item at a time from
        // `counts.stack`) are laid out even when its count steps are not compiled yet.
        let mut depth = counts.stack;
        for view in views {
            if let Some(script) = &view.script {
                let arrivals = script.stack_arrivals() as u64;
                for step in 1..=arrivals {
                    push_stack(coming, depth.saturating_add(step));
                }
            }
            depth = view
                .stack_with_resolving()
                .fold(0_u64, |sum, item| sum.saturating_add(item.count()));
            push_stack(coming, depth);
            for index in 0..PILE_SLOTS {
                let count = count_in(view, index) as u64;
                if count > 0 && !coming.contains(&(index, count)) {
                    coming.push((index, count));
                }
            }
        }
        for index in 0..self.shown.len() {
            let id = float(index);
            layer.forget_prepared(id, |key| self.coming.contains(&(index, count_of(key))));
            for &(_, count) in self.coming.iter().filter(|(pile, _)| *pile == index) {
                layer.prepare(id, key_of(count), || {
                    Self::view(
                        self,
                        Inputs {
                            index,
                            count,
                            words,
                        },
                    )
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

    /// Shows the count of the hovered pile, as found in the last frame, over its top card on
    /// the table at rest, and no other pile's, or none unless `visible`. It also shows the
    /// stack's count above the stack's window once the stack holds `FIRST_STACK_COUNT`
    /// items. Lays nothing out and allocates nothing for what `prepare` laid out.
    fn write(
        &mut self,
        Draw {
            layer,
            table,
            hovered,
            visible,
            stack_count,
            stack_items,
            words,
        }: Draw<'_>,
    ) {
        self.hovered = hovered;
        for index in 0..PILE_SLOTS {
            let pile = (visible && hovered == Some(index))
                .then(|| table.pile_count_anchor(index, table.data().flat.tooltip.gap))
                .flatten();
            self.show_count(
                layer,
                index,
                pile.as_ref().map(|(count, _)| *count as u64),
                words,
            );
            if let Some((_, anchor)) = pile {
                layer.anchor_float(float(index), anchor, FloatLook::default());
            }
        }
        let stack = (visible && stack_count >= FIRST_STACK_COUNT)
            .then(|| table.stack_bounds(stack_items))
            .flatten();
        self.show_count(layer, PILE_SLOTS, stack.map(|_| stack_count), words);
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

    /// Shows `want` as the count of the float at `index`, if it is not already shown.
    fn show_count(&mut self, layer: &mut Layer, index: usize, want: Option<u64>, words: &Words) {
        let id = float(index);
        if want != self.shown[index] {
            if !layer.show_prepared(id, want.map(key_of)) {
                debug_assert!(false, "no count {want:?} is prepared for pile {index}");
                layer.float(
                    id,
                    want.map(|count| {
                        Self::view(
                            self,
                            Inputs {
                                index,
                                count,
                                words,
                            },
                        )
                    }),
                );
            }
            self.shown[index] = want;
        }
    }
}

/// Records `count` as an upcoming stack badge count when it reaches `FIRST_STACK_COUNT`.
fn push_stack(coming: &mut Vec<(usize, u64)>, count: u64) {
    if count >= FIRST_STACK_COUNT && !coming.contains(&(PILE_SLOTS, count)) {
        coming.push((PILE_SLOTS, count));
    }
}

/// The float that shows the count of the pile at `index` (`PileShown::index`), or of the
/// stack when `index` is `PILE_SLOTS`.
fn float(index: usize) -> FloatId {
    if index == PILE_SLOTS {
        floats::STACK_COUNT
    } else {
        floats::PILE_COUNT[index / 3][index % 3]
    }
}

/// The key a count is prepared under.
fn key_of(count: u64) -> u64 {
    count
}

/// The count a key was prepared under.
fn count_of(key: u64) -> u64 {
    key
}

/// How many cards `view` has in the pile at `index`.
fn count_in(view: &PlayerView, index: usize) -> usize {
    let (side, zone) = PileShown::of_index(index);
    if side.is_none() != view.shared.is_some()
        || side.is_some_and(|side| side.index() >= view.players.sides().count())
    {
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
