//! The table's scene objects: one per game object, keyed by the object's slot in the view and
//! kept across updates, so that a card moving between zones is one object throughout.

use std::cell::Cell;
use std::sync::Arc;

use std::f32::consts::FRAC_PI_4;
use vellum_protocol::protocol::{ObjectId, ObjectView, PlayerView, Side, ZoneName};

use glam::{Affine3A, Quat, Vec2, Vec3};

use super::look::Dress;
use super::own::Fights;
use super::pile::{PILE_SLOTS, PileShown, PilesNow, uncovered};
use super::place::{Placement, Rest, RowFits, Rows, Scroll, Zooms};
use super::shadows::Floors;
use super::shown::Shown;
use super::tray::{TrayMotion, TrayOpens};
use super::tray_layout::Held;
use super::{Camera, Layout, Place, PlayerAnchor, ScreenProjection, TableShape};
use crate::faces::{CARD_BACK, Faces};
use kit_base::data::Data;
use kit_base::pose::{Interval, Pose};
use kit_frame::frame::{Band, Draw, FrameBuilder, StateBits};
use kit_space::motion::Track;

mod abilities;
mod card;
mod face;
mod layout;
mod motion;
mod mythic;
mod objects;
mod placement;
mod scroll;

pub(super) use face::face_of;
pub use motion::{Motion, RecordAt, Turn};
pub use motion::{PileCount, ZoneChange};

/// One game object's presence on the table.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct SceneObject {
    pub(super) pose: Pose,
    pub(super) place: Place,
    pub(super) visible: bool,
    tapped: bool,
    /// How many identical permanents or batched stack entries it stands for (`Rest::copies`).
    copies: u64,
    /// Whether its row overlaps it on purpose (`Rest::overlapped`).
    overlapped: bool,
    /// Its index in the view's `objects`, for its name; for an ability, in the view's `stack`.
    view_index: u32,
}

/// The table's scene at rest for one view.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Objects {
    pub(super) cards: Vec<Option<SceneObject>>,
    /// Sorted by number.
    abilities: Vec<(u32, SceneObject)>,
    /// The numbers assigned to the stack's abilities, bottom first.
    pub(crate) numbers: Vec<u32>,
    /// Each library, graveyard and exile pile, by `PileShown::index`.
    pub(crate) piles: [PileShown; PILE_SLOTS],
    rows: Rows,
    /// The cards among `cards` that lie on the table, for contact shadows.
    pub(crate) floors: Floors,
}

impl Objects {
    /// Where the card in `slot` rests, if the scene has one there.
    #[must_use]
    pub fn card_pose(&self, slot: usize) -> Option<Pose> {
        Some(self.cards.get(slot)?.as_ref()?.pose)
    }

    /// Resting card poses in slot order, including empty slots.
    pub fn card_poses(&self) -> impl Iterator<Item = Option<Pose>> + '_ {
        self.cards
            .iter()
            .map(|object| object.as_ref().map(|object| object.pose))
    }

    /// Which groups of each scrollable line of cards are in view.
    #[must_use]
    pub fn rows(&self) -> &Rows {
        &self.rows
    }

    /// The resting poses of the abilities on the stack.
    pub fn ability_poses(&self) -> impl Iterator<Item = (u32, Pose)> + '_ {
        self.abilities.iter().map(|(id, object)| (*id, object.pose))
    }

    /// The scene object of the ability numbered `id`.
    fn ability(&self, id: u32) -> Option<SceneObject> {
        let at = self
            .abilities
            .binary_search_by_key(&id, |(number, _)| *number)
            .ok()?;
        Some(self.abilities[at].1)
    }
}

pub use kit_frame::frame::ABILITY_IDS;

/// The track of the ability numbered `id` in `tracks`, sorted by number, if it has one.
pub fn ability_track(tracks: &[(u32, Track)], id: u32) -> Option<&Track> {
    let at = tracks
        .binary_search_by_key(&id, |(number, _)| *number)
        .ok()?;
    Some(&tracks[at].1)
}

/// The 3D table: the camera and every scene object.
#[derive(Clone, Debug, PartialEq)]
pub struct Table {
    data: Arc<Data>,
    /// The selected profile fitted to the window.
    layout: Layout,
    /// Where each player sits on a table of more than two players, from `layout` and `camera`.
    places: Option<crate::table::PerSide<crate::profiles::Seat>>,
    /// The reference stage projection, shared by the table and screen elements.
    screen_projection: ScreenProjection,
    camera: Camera,
    pub(super) reduce_motion: bool,
    row_fits: RowFits,
    scroll: Scroll,
    /// The cards of the row scrolled last, sliding to their new places.
    slide: scroll::Slide,
    pub(super) objects: Objects,
    placed: Placed,
    /// The face last held up for each card slot, used by the Revealed Cards pile.
    pub(super) revealed: Vec<Option<ObjectView>>,
    /// When each permanent's combat marks began, by slot.
    fights: Fights,
    /// The cards a prompt holds up in its tray, and how they lie and move (`table::tray`).
    pub(super) held: Option<Held>,
    /// The glow over each library while its owner scries (`table::scry_glow`).
    pub(super) scry_glow: crate::table::scry_glow::ScryGlow,
    pub(super) tray: TrayMotion,
    /// The cards shown in the flat layer's boxes, and their moves (`table::shown`).
    pub(super) shown: Shown,
    /// Whether the prompt covers the table and prevents presses there.
    pub(super) prompt_covers: bool,
    /// Whether the open prompt's tray opens in this frame (`PromptCover::tray`).
    pub(super) tray_opens: TrayOpens,
    /// The cover the client gave, of which `prompt_covers` is the answer chosen.
    pub(super) cover: crate::table::PromptCover,
    /// Whether the viewer's hand waits below the window (`Table::set_hand_away`).
    hand_away: bool,
    /// How many players the game seats, which the layout has a region for each of.
    seats: usize,
    /// The opponent the phone pager shows (`table::focus`).
    focus: crate::table::Focus,
}

/// How many objects a table has placed since its count was last taken, for `Work::placed`.
/// Placing reads the table without changing it, so the count is kept in a cell. It is
/// bookkeeping, not what the table shows, so two tables are equal whatever their counts.
#[derive(Clone, Debug, Default)]
struct Placed(Cell<u32>);

impl Placed {
    fn add(&self, objects: usize) {
        let objects = u32::try_from(objects).unwrap_or(u32::MAX);
        self.0.set(self.0.get().saturating_add(objects));
    }
}

impl PartialEq for Placed {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Table {
    pub fn data(&self) -> &Arc<Data> {
        &self.data
    }

    pub fn set_data(&mut self, data: Arc<Data>) {
        self.data = data;
    }

    #[must_use]
    pub fn camera(&self) -> &Camera {
        &self.camera
    }

    #[must_use]
    pub fn layout(&self) -> &Layout {
        &self.layout
    }

    /// Where `side`'s player is drawn: at their life total's anchor on the screen, at the
    /// depth and card height of the viewer's hand.
    #[must_use]
    pub fn player_pose(&self, side: Side) -> Pose {
        let anchor = self.anchor(side).life;
        self.anchor_pose(anchor)
    }

    /// Where a revealed companion starts its flight into the game.
    #[must_use]
    pub fn companion_pose(&self, side: Side) -> Option<Pose> {
        let area = self.profile().companion(side)?;
        let camera = &self.camera;
        let point = camera
            .window
            .size
            .ndc(area.x + area.width / 2.0, area.y + area.height / 2.0);
        Some(camera.screen_pose(
            point,
            self.layout.hand().depth,
            Quat::IDENTITY,
            area.height / camera.window.size.height,
        ))
    }

    /// Where `side`'s unspent mana is drawn, which a streak of mana out of their pool leaves:
    /// at their pool's anchor on the screen, at the depth and card height of the viewer's hand.
    #[must_use]
    pub fn pool_pose(&self, side: Side) -> Pose {
        let mut pose = self.anchor_pose(self.anchor(side).pool);
        let inset = kit_base::tokens::type_style::FLOATING_MANA.size;
        self.camera.move_in_screen(&mut pose, -Vec2::X * inset);
        pose
    }

    /// The centre of the first player counter badge at the HUD's depth.
    #[must_use]
    pub fn counter_pose(&self, side: Side) -> Pose {
        let point = self.life_centre(side) + self.counter_offset(side);
        self.anchor_pose(self.camera.window.size.ndc(point.x, point.y))
    }

    /// The position of the first counter badge relative to its orb.
    #[must_use]
    pub fn counter_offset(&self, side: Side) -> Vec2 {
        // The profile gives the viewer's offset and an opponent's, which every opponent takes.
        let offsets = self.layout.play.life.counter_offsets;
        Vec2::from_array(offsets[usize::from(side != Side::YOU)])
    }

    fn anchor(&self, side: Side) -> &PlayerAnchor {
        &self.layout.region(side).anchor
    }

    /// The pose at `anchor`, a point of the screen in normalized device coordinates.
    fn anchor_pose(&self, anchor: Vec2) -> Pose {
        let hand = self.layout.hand();
        self.camera
            .screen_pose(anchor, hand.depth, Quat::IDENTITY, hand.height)
    }

    /// Whether the viewer's hand waits below the window (`set_hand_away`).
    #[must_use]
    pub fn hand_away(&self) -> bool {
        self.hand_away
    }

    /// Holds the viewer's hand below the window on the desktop layout, or brings it back to
    /// the window's bottom edge, as the web's `handPlacements` holds it `away` while the opening
    /// shows the hand itself (`ui/src/game/handLayout.ts`), so that it is not seen twice and is
    /// dealt out of sight. Takes effect at the next `resize`.
    pub fn set_hand_away(&mut self, away: bool) {
        self.hand_away = away;
    }

    /// The table's current resting objects and abilities.
    #[must_use]
    pub fn objects(&self) -> &Objects {
        &self.objects
    }

    /// Where the object in `slot` rests in the view the table shows, if it shows it.
    #[must_use]
    pub fn rest(&self, slot: usize) -> Option<Pose> {
        self.objects.card_pose(slot)
    }

    /// Where the ability numbered `id` rests in the view the table shows, if it is on its stack.
    #[must_use]
    pub fn ability_rest(&self, id: u32) -> Option<Pose> {
        Some(self.objects.ability(id)?.pose)
    }

    /// The numbers of the abilities on the stack of the view the table shows, bottom first.
    #[must_use]
    pub fn abilities(&self) -> &[u32] {
        &self.objects.numbers
    }

    /// How many objects the table has placed since the last call, and starts counting again.
    pub fn take_placed(&self) -> u32 {
        self.placed.0.take()
    }

    /// Copies the resting places that placement stored for the view the table shows.
    pub fn rests(&self) -> Placement {
        let mut placement = Placement {
            piles: self.objects.piles,
            rows: self.objects.rows,
            abilities: self
                .objects
                .abilities
                .iter()
                .map(|(id, object)| {
                    let rest = Rest {
                        pose: object.pose,
                        place: object.place,
                        visible: object.visible,
                        copies: 1,
                        overlapped: false,
                    };
                    (*id, rest)
                })
                .collect(),
            rests: self
                .objects
                .cards
                .iter()
                .map(|object| {
                    object.map(|object| Rest {
                        pose: object.pose,
                        place: object.place,
                        visible: object.visible,
                        copies: object.copies,
                        overlapped: object.overlapped,
                    })
                })
                .collect(),
            // Only placing a group reads the zooms (`Motion::place` keeps its own).
            zooms: Zooms::default(),
            decisions: None,
        };
        self.unhold(&mut placement);
        placement
    }

    /// Puts every object of `view` at its resting place, and forgets the objects it no longer
    /// holds, as an update with a reset script must. Cards a prompt holds up rest in its tray.
    pub fn apply(&mut self, view: &PlayerView) {
        self.seat(view.players.seats.len(), None);
        self.layout.shape = TableShape::of_view(view);
        let numbers = std::mem::take(&mut self.objects.numbers);
        let placement = self.placement(view, &numbers);
        let placement = self.with_held(placement);
        self.objects = self.objects_for(view, numbers, &placement);
    }

    /// Exchanges the resting scene at the end of a script without allocating.
    /// The cards a prompt holds up stay in its tray.
    pub fn swap_objects(&mut self, objects: &mut Objects) {
        std::mem::swap(&mut self.objects, objects);
        self.rehold();
    }

    /// Writes a resolved element and a draw record for every visible card, with a contact
    /// shadow for each card above what lies under it, and one draw record for the cloth, which
    /// comes last among the opaque records and carries any shade supplied by the region fit.
    /// `view` is the view the table shows. While a script
    /// plays, `motion` gives the objects that move their poses, and the records of the view the
    /// script leads to. A permanent wears the marks its record calls for (`own`). Each card is
    /// drawn from the board-size layer of its face in `faces`, or layer 0 while that face has
    /// none or the viewer does not know the card's name, and its back from the card back's
    /// layer. How each card looks is then changed by `dress`: the effects on it, the marks on
    /// it and the pointer, in that order. `revealed` lists the visible faces in draw order
    /// with the interval over which each grows into place.
    pub fn write(
        &self,
        view: &PlayerView,
        motion: Option<Motion<'_>>,
        faces: &Faces,
        dress: &Dress<'_>,
        revealed: impl Iterator<Item = (ObjectId, Interval)> + Clone,
        builder: &mut FrameBuilder,
    ) {
        let back = faces.board_layer_of(CARD_BACK).unwrap_or(0);
        let piles = self.piles_now(motion, dress.now);
        let handed_waiting = self.handed_waiting(motion);
        builder.camera(self.camera.view_projection);
        let slots = motion
            .map_or(0, |motion| motion.tracks.len())
            .max(self.objects.cards.len());
        for slot in 0..slots {
            builder.visit();
            // A box shows the card as the table holds it at rest, in the view the table shows,
            // which the screen laying the box out was drawn from: while a script plays, the
            // card it moves may already have left for another zone, or its slot hold another
            // card, as a mulligan's new hand reuses the old hand's slots.
            let boxed = (self.in_box(slot))
                .then(|| self.objects.cards.get(slot).copied().flatten())
                .flatten();
            let Some((mut object, mut drawn, mut under_way)) =
                (self.object_at(slot, view, (motion, &piles), builder)).or_else(|| {
                    boxed.and_then(|resting| {
                        let record = view.objects.get(resting.view_index as usize)?;
                        Some((resting, record, false))
                    })
                })
            else {
                self.fights.forget(slot);
                continue;
            };
            let track = motion.and_then(|motion| Some((motion.tracks.get(slot)?, motion.t)));
            let paused = track.is_some_and(|(track, time)| track.paused(time));
            let between_zones =
                motion.is_some_and(|motion| self.waiting_between_zones(slot, motion));
            let layout_motion =
                under_way && !paused && !track.is_some_and(|(track, time)| track.crossing(time));
            // A card at rest in a row that scrolled slides to its new place, as one does into
            // or out of a prompt's tray.
            under_way = under_way || self.slide_look(slot, &mut object, dress.now);
            under_way = under_way || self.tray_look(slot, &mut object, dress.now);
            // A card a box shows takes no effect there: its effects play where the table holds
            // it, as the web's opening and viewer draw their own copy of the card while the
            // stage's card plays the script (`write_card`).
            let held_at = boxed.map(|_| object.pose);
            if let Some(resting) = boxed
                && let Some(record) = view.objects.get(resting.view_index as usize)
            {
                (object, drawn) = (resting, record);
            }
            under_way = self.shown_look(slot, &mut object, dress.now) || under_way;
            if !object.visible || (dress.hands_hidden && drawn.zone == ZoneName::Hand) {
                self.fights.forget(slot);
                continue;
            }
            let mut state = u32::from(under_way || paused) * StateBits::MOVING;
            if (layout_motion && !self.in_tray(slot) && boxed.is_none())
                || (self.tray.reordering && self.tray_carries(slot, dress.now))
            {
                state |= StateBits::LAYOUT_MOTION;
            }
            let landed =
                object.place.on_battlefield() && drawn.summoning_sick && self.landed(slot, motion);
            let left = self.toward_stack(slot, (view, drawn), motion);
            self.write_card(
                slot,
                (&object, drawn, (under_way, state), (held_at, landed, left)),
                (view, faces),
                (back, dress, handed_waiting || between_zones),
                builder,
            );
        }
        self.write_piles(
            &piles,
            (dress.now, dress.pile_names, dress.focused_pile),
            builder,
        );
        self.write_tray_library(back, builder);
        self.write_abilities(view, motion, faces, (back, dress), builder);
        self.write_revealed(faces, (back, dress.now), revealed, builder);
        self.write_floor(dress.tabletop, builder);
        let ambient = &self.data().own.ambient;
        super::ambient::write(
            &self.camera,
            self.layout.cloth.depth,
            ambient,
            dress.now,
            builder,
        );
        self.write_tray_grids(builder);
    }

    /// The floor uses the same camera, shade and cloth before a game view arrives.
    pub fn write_floor(&self, image: Option<u16>, builder: &mut FrameBuilder) {
        let cloth = self.layout.cloth;
        let cloth_transform = Affine3A::from_scale_rotation_translation(
            Vec3::new(
                cloth.size / self.camera.data.card.width,
                cloth.size / self.camera.data.card.height,
                1.0,
            ),
            glam::Quat::IDENTITY,
            Vec3::new(0.0, 0.0, -cloth.depth),
        );
        let mut tabletop = image.map_or_else(
            || Draw::tabletop(cloth_transform, [255; 4]),
            |layer| Draw::tabletop_image(cloth_transform, layer),
        );
        if let Some(shade) = self.layout.tabletop_shade {
            tabletop = tabletop.with_tabletop_shade(shade.centre, shade.radii);
        }
        builder.draw(Band::Opaque, tabletop);
    }

    /// The object in `slot` as this frame draws it, its current record, and whether it is
    /// moving: at rest in `view`, or at its pose on its track while a script plays. `None` for a
    /// slot with no object.
    fn object_at<'v>(
        &self,
        slot: usize,
        view: &'v PlayerView,
        (motion, piles): (Option<Motion<'v>>, &PilesNow),
        builder: &mut FrameBuilder,
    ) -> Option<(SceneObject, &'v ObjectView, bool)> {
        let resting = self.objects.cards.get(slot).copied().flatten();
        let copies = motion
            .and_then(|motion| motion.copies(slot))
            .unwrap_or_else(|| resting.map_or(1, |object| object.copies));
        let before_record = resting.and_then(|rest| view.objects.get(rest.view_index as usize));
        let track = motion.and_then(|motion| {
            let track = motion.tracks.get(slot)?;
            (!track.segments().is_empty()).then_some((motion, track))
        });
        let last = |motion: Motion<'_>| motion.finals.cards.get(slot).copied().flatten();
        let uncovered = resting.is_some_and(|resting| {
            !resting.visible
                && (piles.shows(slot)
                    || motion.is_some_and(|motion| uncovered(resting, last(motion))))
        });
        let Some((motion, track)) = track else {
            let mut resting = resting?;
            resting.visible |= uncovered;
            // A card that stands still shows its latest step's record and place once that step
            // takes effect.
            if let Some(motion) = motion
                && let Some(drawn) = motion.record_at(slot)
            {
                let place = motion.place_at(slot).unwrap_or(resting.place);
                let object = SceneObject {
                    place,
                    copies,
                    ..resting
                };
                return Some((object, drawn, false));
            }
            return Some((SceneObject { copies, ..resting }, before_record?, false));
        };
        let last = last(motion);
        let after_record = last.and_then(|last| motion.view.objects.get(last.view_index as usize));
        // A card a row has scrolled out of view rests undrawn at the row's nearer end
        // (`rows::beyond_right` for the right end), as does a card under the top two of a pile.
        // One out of view before the script and after it stays undrawn while it slides, or only
        // drops a layer because a card before it left, or it would cover the cards there. A card
        // that changes place is drawn on its way, wherever it starts or ends, and so is one a
        // step's own verb moves across the table, such as a flight to the end of its row: it
        // leaves from where it rests undrawn. Before its track first moves it, a card is drawn as
        // where it rests is; once its track has ended, as where the script leaves it is.
        let moves = resting.zip(last).is_some_and(|(a, b)| a.place != b.place);
        if !moves
            && !uncovered
            && !resting.is_some_and(|object| object.visible)
            && !last.is_some_and(|object| object.visible)
            && !track.carried(motion.t)
        {
            return None;
        }
        let begun = track.begun(motion.t) || (moves && track.acted(motion.t));
        match (resting, last) {
            (Some(resting), _) if !begun => {
                if !resting.visible && !uncovered {
                    return None;
                }
            }
            (_, Some(last))
                if !last.visible && !uncovered && !piles.shows(slot) && track.settled(motion.t) =>
            {
                return None;
            }
            _ => {}
        }
        builder.segment();
        let pose = track.pose_at(motion.t);
        let drawn = motion.record_at(slot).or(before_record).or(after_record)?;
        let place = motion
            .place_at(slot)
            .or_else(|| resting.map(|rest| rest.place))
            .or_else(|| last.map(|last| last.place))?;
        let base = resting.or(last)?;
        // A permanent that taps or untaps on its track reads as tapped once it has turned
        // more than half of its quarter turn, from the middle of its step.
        let tapped = (drawn.tapped || [resting, last].iter().flatten().any(|object| object.tapped))
            && pose.rotation.angle_between(Quat::IDENTITY) > FRAC_PI_4;
        // A card overlaps its row's other cards on purpose as where it rests does until its track
        // begins, and as where the script leaves it does once the track has settled. Its row
        // does not lay it out at all while it is on its way, which may hold it up large to be
        // read, nor before its track begins if it rests elsewhere, as a spell waits on the stack
        // for the step that puts it in its row. Only a card in a row wears it.
        let in_row = matches!(place, Place::Card { row: Some(_), .. });
        let overlapped = in_row
            && if !begun {
                resting
                    .filter(|rest| rest.place == place)
                    .is_none_or(|rest| rest.overlapped)
            } else if track.settled(motion.t) {
                last.map_or(base.overlapped, |last| last.overlapped)
            } else {
                // A frame in which a card moves is not judged, so only a paused card needs it.
                !track.moving(motion.t)
            };
        // A card in its row that its track has paused, between two of its segments, stands where
        // the script leaves it when it is bound for the foot of a pile there, which the row's
        // other cards cover almost wholly. It takes no press of its own from then, as it won't
        // once the script has run on and the pile count says so: a card that took one while it
        // lay under the top card had no area where a press reached it.
        let paused = begun && !track.settled(motion.t) && !track.moving(motion.t);
        let copies = if paused && in_row && !moves && last.is_some_and(|last| last.copies == 0) {
            0
        } else {
            copies
        };
        let object = SceneObject {
            pose,
            visible: pose.opacity > 0.0,
            tapped,
            place,
            copies,
            overlapped,
            ..base
        };
        Some((object, drawn, track.moving(motion.t)))
    }
}
