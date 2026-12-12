//! The cards a prompt holds up in its tray (docs/vellum-3d.md, "Objects and placement"): where
//! the table rests them while the tray is up, and how they move into it and back out of it.
//! Where in the tray each card lies is `tray_layout`'s.

use vellum_protocol::protocol::{ObjectId, PlayerView};

use super::scene::SceneObject;
use super::tray_layout::{Held, TrayArrangement, TrayKind, TrayPoses, tray_poses};
use super::{Placement, Rest, Table};
use kit_base::pose::between;
use kit_base::pose::{Curve, Pose};
use kit_frame::frame::{Band, Draw, FrameBuilder, OBJECTS};
use kit_ui::input::FaceSize;

mod grid;
pub use grid::TrayScroll;

impl Placement {
    /// A card keeps its zone's `Place` so that a script can still find it there.
    fn hold(&mut self, cards: &[(ObjectId, Pose)]) {
        for &(slot, pose) in cards {
            if let Some(rest) = self.get(slot).copied() {
                self.set(
                    slot,
                    Rest {
                        pose,
                        visible: true,
                        ..rest
                    },
                );
            }
        }
    }
}

/// The cards of a tray on their way into it or back out of it: for each slot, where the card
/// was drawn as the move began, which it goes from to where it now rests over `over` (in
/// nanoseconds since the client started), eased by `curve`. A move that is waiting for its
/// first frame, or for the script that answers a closed prompt to start, has no `over` yet,
/// only its length.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TrayMotion {
    /// Where each card held up lies in the tray, and, by slot, where it rests in its zone and
    /// whether it is drawn there, which scripts are played from (`Table::rests`).
    poses: Vec<(ObjectId, Pose)>,
    /// The card backs a put-back's library is drawn with in the tray, the deepest first.
    library: Vec<Pose>,
    arrangement: TrayArrangement,
    zone: Vec<Option<(Pose, bool)>>,
    from: Vec<Option<Start>>,
    movement: u64,
    over: Option<(u64, u64)>,
    /// A move that has not begun yet (`over` is `None`).
    waiting: Option<Wait>,
    /// The tray follows the script when a prompt answer schedules its return.
    scripted: bool,
    /// The cards a let-go puts back, by slot, which `Show::place_let_go` looks for in the steps
    /// of the script that answers the closed prompt.
    letting: Vec<usize>,
    curve: Curve,
    /// Whether the cards are going back out of the tray.
    leaving: bool,
    /// The cards are sliding within the tray, above its shade.
    pub(super) reordering: bool,
    /// The cards the tray let go that a script took over, which wait where the tray held them
    /// up until their own step carries them on (`Show::hand_over_tray`).
    handed: Vec<usize>,
    /// The `now` of the latest frame.
    now: u64,
}

/// A starting pose belongs to one tray movement. A card can leave the tray and later
/// appear on the battlefield or in a pile under the same slot.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Start {
    pose: Pose,
    movement: u64,
}

impl TrayMotion {
    /// Room for every slot, so that no move allocates.
    pub(crate) fn new() -> Self {
        Self {
            poses: Vec::new(),
            library: Vec::new(),
            arrangement: TrayArrangement::default(),
            zone: vec![None; OBJECTS],
            from: vec![None; OBJECTS],
            movement: 0,
            over: None,
            waiting: None,
            scripted: false,
            letting: Vec::with_capacity(OBJECTS),
            curve: Curve::EASE_OUT,
            leaving: false,
            reordering: false,
            handed: Vec::with_capacity(OBJECTS),
            now: 0,
        }
    }

    /// A reordering or resize clamps the grid's previous scroll to its new bounds.
    fn set_arrangement(&mut self, mut arrangement: TrayArrangement) {
        for (grid, old) in arrangement.grids.iter_mut().zip(&self.arrangement.grids) {
            grid.view.scroll_to(old.view.offset());
        }
        self.arrangement = arrangement;
    }

    /// How far through the move is at `now`, eased, or `None` once it is over. A move that has
    /// not begun has the cards where they were drawn as it was asked for.
    fn share(&self, now: u64) -> Option<f32> {
        let Some((from, to)) = self.over else {
            return self.waiting.map(|_| self.curve.ease(0.0));
        };
        if now >= to {
            return None;
        }
        #[expect(
            clippy::cast_precision_loss,
            reason = "a move lasts well under a second of nanoseconds"
        )]
        let elapsed = now.saturating_sub(from) as f32 / (to - from).max(1) as f32;
        Some(self.curve.ease(elapsed))
    }

    /// Records a start for the next movement while the current starts are still available
    /// to sample the positions of cards already moving.
    fn starts(&mut self, slot: usize, pose: Pose) {
        if let Some(from) = self.from.get_mut(slot) {
            *from = Some(Start {
                pose,
                movement: self.movement + 1,
            });
        }
    }

    fn from(&self, slot: usize) -> Option<Pose> {
        let start = self.from.get(slot).copied().flatten()?;
        (start.movement == self.movement).then_some(start.pose)
    }
}

/// A move of the tray's cards that has not begun: how long it takes, in nanoseconds, and the
/// number of the script whose start places it (`Table::start_let_go`), if it waits for one
/// rather than for the next frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Wait {
    length: u64,
    script: Option<usize>,
}

/// Whether the open prompt covers the table (`Table::cover_for_prompt`), as two answers: while
/// scripts still play, when the flat layer that draws the prompt is closed, and once they have
/// played out and the layer is open. The client decides the cover before the frame plays its
/// scripts, and a script can end in that frame, so the table chooses between the answers just
/// before it writes its cards. A single answer from the frame before let the table's cards take
/// presses under a ways chooser ("Tap Floodfarm Verge for {W}") that opened in that frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PromptCover {
    pub playing: bool,
    pub settled: bool,
    /// Whether the open prompt holds cards up in its tray once the scripts have played out. The
    /// tray's shade opens with the layer in the frame the scripts end, a frame before
    /// `Table::held` knows of the tray, so an arrow still fading out in that frame would be drawn
    /// over the shade.
    pub tray: bool,
}

/// Whether the open prompt's tray of held cards opens in this frame (`PromptCover::tray`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TrayOpens {
    #[default]
    Closed,
    Open,
}

impl Table {
    /// Holds up the cards `held` names, or none: from the next placement on, they rest in the
    /// tray rather than in their zones.
    pub fn hold(&mut self, held: Option<Held>) {
        self.held = held;
    }

    /// Covers the table for the open prompt, or uncovers it: while the prompt lists what it asks
    /// about over the table on a shade of its own, such as an order's waiting triggers, no card
    /// of the table takes a press (`pressable`). Which of `cover`'s answers holds is chosen now
    /// for `settled`, and again by `settle_cover`.
    pub fn cover_for_prompt(&mut self, cover: PromptCover, settled: bool) {
        self.cover = cover;
        self.settle_cover(settled);
    }

    /// Chooses the answer of the cover `cover_for_prompt` gave for whether the scripts have
    /// played out (`settled`), as they may have in the frame being drawn.
    pub fn settle_cover(&mut self, settled: bool) {
        self.prompt_covers = if settled {
            self.cover.settled
        } else {
            self.cover.playing
        };
        self.tray_opens = if settled && self.cover.tray {
            TrayOpens::Open
        } else {
            TrayOpens::Closed
        };
    }

    /// Whether the open prompt shades the table, by listing its choices over it
    /// (`prompt_covers`) or by holding cards up in its tray, which the table knows of only after
    /// the frame that opens it (`PromptCover::tray`).
    #[must_use]
    pub fn prompt_shades(&self) -> bool {
        self.prompt_covers || self.tray_opens == TrayOpens::Open
    }

    /// Whether the open prompt lists what it asks about over the table on a shade of its own
    /// (`cover_for_prompt`).
    #[must_use]
    pub fn prompt_covers(&self) -> bool {
        self.prompt_covers
    }

    /// Whether the card in `slot` is held up in the tray.
    #[must_use]
    pub fn in_tray(&self, slot: usize) -> bool {
        self.held.as_ref().is_some_and(|held| {
            (held.piles.iter().flatten()).any(|card| usize::from(card.0) == slot)
        })
    }

    /// Whether the card in `slot` may be hovered: not behind a viewer or a modal prompt's shade
    /// (`cover_for_prompt`), and when a prompt holds cards up in its tray, only a card in the
    /// tray (`in_tray`). Cards shown inside a viewer's boxes (`in_box`) remain hoverable.
    #[must_use]
    pub fn hoverable(&self, slot: usize) -> bool {
        self.in_box(slot)
            || (!self.covered()
                && !self.prompt_covers
                && self.held.as_ref().is_none_or(|_| self.in_tray(slot)))
    }

    /// Whether a press may reach the card in `slot`, resting at `place`: one where the pointer
    /// reaches cards, while no tray is up; and while one is, only a card in it, as the shade the
    /// web interface lays over the table under a tray takes the pointer (`coversTable` in
    /// `ui/src/stage/prompt.ts`). None while the table is covered, by a viewer or by the open
    /// prompt (`cover_for_prompt`). Scripts are played from where the cards rest in their
    /// zones: only the table's own resting places put them in the tray.
    ///
    /// The table takes no card presses while a card released by the tray or pointer waits
    /// for its own step (`waiting`, from `handed_waiting`). The card can cover the battlefield
    /// until it starts to move.
    pub(super) fn pressable(&self, slot: usize, place: crate::table::Place, waiting: bool) -> bool {
        match self.held {
            _ if self.covered() => false,
            // The hand held below the window lies under the opening, whose overlay takes the
            // pointer, as the web's does; the cards the opening shows in its boxes still take
            // presses.
            _ if self.hand_away() && is_your_hand(place) && !self.in_box(slot) => false,
            // A card tucked in the stack at an end of a scrolling fan is pressed once it is
            // scrolled out; a press on the stack goes to its top card.
            Some(_) => self.in_tray(slot) && !self.tray_tucked(slot),
            None => !waiting && !self.prompt_covers && super::takes_pointer(place),
        }
    }

    /// Whether a card handed to the playing script still waits where the tray or pointer
    /// released it because its track has yet to move it.
    pub(super) fn handed_waiting(&self, motion: Option<super::Motion<'_>>) -> bool {
        motion.is_some_and(|motion| {
            (self.tray.handed.iter().copied())
                .chain(motion.pointer_handoff)
                .any(|slot| {
                    motion
                        .tracks
                        .get(slot)
                        .is_some_and(|track| !track.begun(motion.t))
                })
        })
    }

    /// The cards held up in the tray, if any.
    #[must_use]
    pub fn held(&self) -> Option<&Held> {
        self.held.as_ref()
    }

    /// Where each card of `held` lies in the tray for this window, by slot, and the backs of a
    /// put-back's library.
    #[must_use]
    pub fn tray_poses(&self, held: &Held) -> TrayPoses {
        tray_poses(held, self.layout().tray, self.camera())
    }

    /// Moves the other cards around a dragged card's proposed slot. The prompt's order
    /// stays in `held` until its reply. Passing no move brings that order back.
    pub fn preview_tray_order(
        &mut self,
        moving: Option<(usize, usize)>,
        carried: Option<usize>,
        over: (u64, u64),
        curve: Curve,
    ) {
        let Some(held) = self
            .held
            .as_ref()
            .filter(|held| held.kind == TrayKind::SingleBox)
        else {
            return;
        };
        let [cards] = held.piles.as_slice() else {
            return;
        };
        let unchanged = if let Some((from, to)) = moving {
            cards
                .get(from)
                .zip(self.tray.poses.get(to))
                .is_some_and(|(card, pose)| *card == pose.0)
        } else {
            cards
                .iter()
                .copied()
                .eq(self.tray.poses.iter().map(|(card, _)| *card))
        };
        if unchanged {
            return;
        }
        let mut preview = held.clone();
        if let Some((from, to)) = moving {
            let cards = &mut preview.piles[0];
            if from >= cards.len() || to >= cards.len() {
                return;
            }
            let card = cards.remove(from);
            cards.insert(to, card);
        }
        let poses = self.tray_poses(&preview);
        self.move_tray(poses, over, curve, true, carried);
    }

    /// Holds up the cards of `held`, each going from where it is drawn now to its place in
    /// `poses` (from `tray_poses`) over `over`, in nanoseconds since the client started, eased
    /// by `curve`. A put-back's library is drawn there at once. Allocates nothing.
    pub fn lift(&mut self, held: Held, poses: TrayPoses, over: (u64, u64), curve: Curve) {
        // An accepted drop already has its destinations in the preview.
        if !self.tray.reordering
            || held.kind != TrayKind::SingleBox
            || self.tray.poses != poses.cards
        {
            self.move_tray(poses, over, curve, false, None);
        }
        self.held = Some(held);
    }

    fn move_tray(
        &mut self,
        poses: TrayPoses,
        over: (u64, u64),
        curve: Curve,
        reordering: bool,
        carried: Option<usize>,
    ) {
        let TrayPoses {
            cards: poses,
            library,
            arrangement,
        } = poses;
        // A card the new tray leaves out, such as one the previous prompt held up, goes back
        // to its zone. Left at its place in the old tray, it rested there in the table's
        // resting places, which scripts are played from (`unhold` puts back only the cards the
        // tray still holds).
        for index in 0..self.tray.poses.len() {
            let slot = self.tray.poses[index].0;
            if poses.iter().any(|&(kept, _)| kept == slot) {
                continue;
            }
            let at = usize::from(slot.0);
            let (Some(Some(mut object)), Some(Some((pose, visible)))) = (
                self.objects.cards.get(at).copied(),
                self.tray.zone.get(at).copied(),
            ) else {
                continue;
            };
            let drawn = self.tray_drawn(at, object);
            self.tray.starts(at, drawn);
            object.pose = pose;
            object.visible = visible;
            self.objects.cards[at] = Some(object);
        }
        for &(slot, pose) in &poses {
            let slot = usize::from(slot.0);
            let Some(Some(mut object)) = self.objects.cards.get(slot).copied() else {
                continue;
            };
            let drawn = self.tray_drawn(slot, object);
            // The pointer poses the card while it is held and after it is released.
            if carried != Some(slot) && (!reordering || drawn != pose) {
                self.tray.starts(slot, drawn);
            }
            if !self.in_tray(slot)
                && let Some(zone) = self.tray.zone.get_mut(slot)
            {
                *zone = Some((object.pose, object.visible));
            }
            object.pose = pose;
            object.visible = true;
            self.objects.cards[slot] = Some(object);
        }
        self.tray.movement += 1;
        self.tray.poses = poses;
        self.tray.library = library;
        self.tray.set_arrangement(arrangement);
        self.tray.over = (!self.reduce_motion).then_some(over);
        self.tray.waiting = None;
        self.tray.scripted = false;
        self.tray.curve = curve;
        self.tray.leaving = false;
        self.tray.reordering = reordering;
        self.tray.handed.clear();
    }

    /// Where each card held up rests in its zone in `view`, the view the table shows, for
    /// `let_go`: its pose and whether it is drawn there.
    #[must_use]
    pub fn zone_rests(&self, view: &PlayerView) -> Vec<(ObjectId, Pose, bool)> {
        let Some(held) = &self.held else {
            return Vec::new();
        };
        let placement = self.placement(view, &self.objects.numbers);
        (held.piles.iter().flatten())
            .filter_map(|&slot| {
                let rest = placement.get(slot)?;
                Some((slot, rest.pose, rest.visible))
            })
            .collect()
    }

    /// Lets the cards held up go back to their places in `rests` (from `zone_rests`) over
    /// `length` nanoseconds, eased by `curve`: each rests there from now on and is drawn on its
    /// way. The move begins at the next frame, or, where `script` names the script that answers
    /// the closed prompt, when that script's start places it (`start_let_go`); until then each
    /// card is drawn where the tray held it. A card a script moves meanwhile starts from the
    /// tray instead (`Show::hand_over_tray`). Allocates nothing.
    pub fn let_go(
        &mut self,
        rests: &[(ObjectId, Pose, bool)],
        (length, script): (u64, Option<usize>),
        curve: Curve,
    ) {
        if self.held.take().is_none() {
            return;
        }
        self.tray.letting.clear();
        (self.tray.letting).extend(rests.iter().map(|&(slot, ..)| usize::from(slot.0)));
        for &(slot, pose, visible) in rests {
            let index = usize::from(slot.0);
            let Some(Some(mut object)) = self.objects.cards.get(index).copied() else {
                continue;
            };
            let drawn = self.tray_drawn(index, object);
            let drawn = self.tray_start(index, object.pose, drawn);
            self.tray.starts(index, drawn);
            object.pose = pose;
            object.visible = visible;
            self.objects.cards[index] = Some(object);
        }
        self.tray.movement += 1;
        self.tray.poses.clear();
        self.tray.library.clear();
        self.tray.arrangement = TrayArrangement::default();
        self.tray.over = None;
        self.tray.scripted = script.is_some();
        self.tray.waiting =
            (!self.reduce_motion || self.tray.scripted).then_some(Wait { length, script });
        self.tray.curve = curve;
        self.tray.leaving = true;
        self.tray.reordering = false;
    }

    /// The number of the script whose start places the let-go of the tray's cards, while one
    /// waits for it, and the cards it lets go, by slot.
    pub fn let_go_waits_for(&self) -> Option<(usize, &[usize])> {
        let script = self.tray.waiting?.script?;
        Some((script, &self.tray.letting))
    }

    /// Begins the let-go that waits for a script at `at`, in nanoseconds since the client
    /// started, and returns how long it takes.
    pub fn start_let_go(&mut self, at: u64) -> u64 {
        let Some(Wait { length, .. }) = self.tray.waiting.take() else {
            return 0;
        };
        self.tray.over = Some((at, at + length));
        length
    }

    pub(super) fn finish_tray_motion(&mut self) {
        // When a prompt's answer determines the timing, the cards still wait for that beat.
        if !self.tray.scripted {
            self.tray.waiting = None;
            self.tray.over = None;
        }
    }

    /// Takes `now`, the time of the frame being drawn, and begins a move of the tray's cards
    /// that waits for it.
    pub(super) fn advance_tray(&mut self, now: u64) {
        self.tray.now = now;
        if let Some(Wait {
            length,
            script: None,
        }) = self.tray.waiting
        {
            self.tray.waiting = None;
            self.tray.over = Some((now, now + length));
        }
    }

    /// Where the card in `slot`, resting as `object` says, is drawn now: part of the way through
    /// a move of the tray's, or where it rests.
    fn tray_drawn(&self, slot: usize, mut object: SceneObject) -> Pose {
        self.tray_look(slot, &mut object, self.tray.now);
        object.pose
    }

    /// Where the card in `slot` is drawn at `now`, given `pose`, where the playing script's track
    /// or its rest puts it: moved as `write` moves it, by the slide of a row that scrolled, the
    /// tray's move into or out of the tray, and the box that shows it. `pose` itself for a slot
    /// the table holds no card in.
    #[must_use]
    pub fn drawn_pose(&self, slot: usize, pose: Pose, now: u64) -> Pose {
        let Some(mut object) = self.objects.cards.get(slot).copied().flatten() else {
            return pose;
        };
        object.pose = pose;
        self.slide_look(slot, &mut object, now);
        self.tray_look(slot, &mut object, now);
        self.shown_look(slot, &mut object, now);
        object.pose
    }

    /// Changes `object`, the card in `slot` as it rests, for the move of the tray's cards under
    /// way at `now`: it is drawn part of the way from where it was as the move began. Returns
    /// whether it moves.
    pub(super) fn tray_look(&self, slot: usize, object: &mut SceneObject, now: u64) -> bool {
        let clip = self.tray_grid_rest(slot, object);
        let moving = self.tray.share(now).zip(self.tray.from(slot));
        if let Some((share, from)) = moving {
            object.pose = between(&from, &object.pose, share);
        }
        self.clip_tray_card(object, clip);
        // A card buried in a fan's end stack is left undrawn at rest. While the tray's cards
        // move, it is drawn, since it may be on its way into or out of the stack.
        if moving.is_none() && self.tray_buried(slot) {
            object.visible = false;
        }
        moving.is_some()
    }

    /// Whether the move of the tray's cards under way at `now` carries the card in `slot`
    /// (`tray_look`).
    pub(super) fn tray_carries(&self, slot: usize, now: u64) -> bool {
        self.tray.share(now).is_some() && self.tray.from(slot).is_some()
    }

    /// Whether a card of the tray moves at `now`. A let-go that waits for its script holds
    /// still until the script places it.
    #[must_use]
    pub fn tray_moving(&self, now: u64) -> bool {
        self.tray.over.is_some_and(|(_, to)| now < to)
            || self.tray.waiting.is_some_and(|wait| wait.script.is_none())
    }

    /// Whether the tray has let its cards go and no script has started since: the script that
    /// starts next moves each card it moves from where the tray let it go
    /// (`Show::hand_over_tray`).
    pub fn tray_leaving(&self) -> bool {
        self.tray.leaving
    }

    /// The list the tray keeps of the cards a script took over, emptied, for the caller to fill
    /// and give back with `handed_over_tray`. It has room for every slot, so that filling it
    /// allocates nothing during a frame.
    pub fn take_handed(&mut self) -> Vec<usize> {
        let mut handed = std::mem::take(&mut self.tray.handed);
        handed.clear();
        handed
    }

    /// A script has taken over the cards the tray let go: those in `handed` (the list from
    /// `take_handed`) wait where the tray held them up until the script's tracks move them.
    pub fn handed_over_tray(&mut self, handed: Vec<usize>) {
        self.tray.leaving = false;
        self.tray.handed = handed;
    }

    /// Where the card in `slot` was drawn as the tray began to let it go, while no script has
    /// taken the tray's cards over yet.
    pub fn letting_go(&self, slot: usize) -> Option<Pose> {
        if !self.tray.leaving {
            return None;
        }
        self.tray.from(slot)
    }

    /// `placement` with the cards held up in the tray, where this window lays it out.
    pub(super) fn with_held(&mut self, mut placement: Placement) -> Placement {
        if let Some(held) = &self.held {
            let TrayPoses {
                cards,
                library,
                arrangement,
            } = self.tray_poses(held);
            // Scripts are played from where the cards rest in their zones (`unhold`).
            for &(slot, _) in &cards {
                let index = usize::from(slot.0);
                if let (Some(rest), Some(zone)) =
                    (placement.get(slot), self.tray.zone.get_mut(index))
                {
                    *zone = Some((rest.pose, rest.visible));
                }
            }
            placement.hold(&cards);
            self.tray.poses = cards;
            self.tray.library = library;
            self.tray.set_arrangement(arrangement);
        }
        placement
    }

    /// Puts each card held up back at its place in the tray, after the scene objects were
    /// exchanged for a script's, which are played from the cards' zones. Allocates nothing.
    pub(super) fn rehold(&mut self) {
        for &(slot, pose) in &self.tray.poses {
            let index = usize::from(slot.0);
            if let Some(Some(object)) = self.objects.cards.get_mut(index) {
                if let Some(zone) = self.tray.zone.get_mut(index) {
                    *zone = Some((object.pose, object.visible));
                }
                object.pose = pose;
                object.visible = true;
            }
        }
    }

    /// Gives each card held up its place in its zone in `placement`, the table's resting
    /// places, for the scripts played from them: the tray is the table's to draw, not theirs.
    pub(super) fn unhold(&self, placement: &mut Placement) {
        for &(slot, _) in &self.tray.poses {
            let index = usize::from(slot.0);
            let (Some(Some(rest)), Some(Some((pose, visible)))) = (
                placement.rests.get_mut(index),
                self.tray.zone.get(index).copied(),
            ) else {
                continue;
            };
            rest.pose = pose;
            rest.visible = visible;
        }
    }

    /// Writes the tray's library card backs under its face-up cards and
    /// like them over the tray's shade, each showing the card back's layer `back` on its face.
    /// Allocates nothing.
    pub(super) fn write_tray_library(&self, back: u16, builder: &mut FrameBuilder) {
        if self.tray.library.is_empty() {
            return;
        }
        let library_grid = usize::from(
            self.held
                .as_ref()
                .is_some_and(|held| held.kind == TrayKind::Surveil),
        );
        let view = self
            .tray
            .arrangement
            .grids
            .get(library_grid)
            .map(|grid| &grid.view);
        let clip_id = view
            .and_then(|view| builder.clip(view.clip()?))
            .unwrap_or(0);
        for &pose in &self.tray.library {
            let pose = view.map_or(pose, |view| view.pose(self.camera(), pose));
            let draw = Draw::card(
                pose.transform(),
                [255; 4],
                FaceSize::Board,
                back,
                back,
                0.0,
                0.0,
            )
            .with_clip(clip_id);
            builder.draw(Band::LayerCards, draw);
        }
    }
}

/// Whether `place` is the viewer's hand.
fn is_your_hand(place: crate::table::Place) -> bool {
    matches!(
        place,
        crate::table::Place::Card {
            zone: vellum_protocol::protocol::ZoneName::Hand,
            side: vellum_protocol::protocol::Side::YOU,
            ..
        }
    )
}
