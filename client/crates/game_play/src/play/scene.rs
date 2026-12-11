//! What the writers of light and effects are given to ask where things are in a frame, whether
//! they are moving, and which way their controllers face.

use vellum_protocol::protocol::{ObjectId, PlayerView, Side, ZoneName};
use vellum_protocol::script::Subject;

use super::Show;
use game_table::table::{
    Dress, HudAnchor, Motion, PileShown, Table, ability_track, has_attachments, host_slot,
};
use glam::{Quat, Vec2};
use kit_base::pose::Pose;
use kit_base::tokens::{size, type_style};
use kit_frame::frame::{
    AnchorBox, EffectTarget, ElementId, Endpoint, FrameBuilder, NodeRef, PaintBand, Resolved,
    StateBits, ability_element,
};
use kit_fx::effects::{Reach, shake};

use crate::art::orb;
use crate::light::{Span, marks};

/// The table target keyboard focus is on while its highlight shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focused {
    /// A card, stack ability or player.
    Subject(Subject),
    /// A pile (`PileShown` index, element id `PILE_IDS + index`).
    Pile(usize),
}

impl Show {
    /// Advances playback to `now` and writes the table with both hands visible.
    pub fn frame(&mut self, now: u64, builder: &mut FrameBuilder) {
        self.frame_with_hands(now, true, builder);
    }

    /// Draws the current session without a fallback floor.
    pub fn frame_with_hands(&mut self, now: u64, show_hands: bool, builder: &mut FrameBuilder) {
        self.frame_with_floor(now, show_hands, None, builder);
    }

    /// Draws `focused` as focused (`StateBits::FOCUSED` and focus ring) from the next frame, or
    /// no table target with `None`.
    pub fn set_focused(&mut self, focused: Option<Focused>) {
        self.focused = focused;
    }

    /// The player whose life orb carries keyboard focus, if any.
    #[must_use]
    pub fn focused_player(&self) -> Option<Side> {
        match self.focused {
            Some(Focused::Subject(Subject::Player { player })) => Some(player),
            _ => None,
        }
    }

    /// Draws the table and applies the screen shake before culling its shadows.
    pub(super) fn write_table(
        &self,
        shown: &PlayerView,
        motion: Option<Motion<'_>>,
        now: u64,
        show_hands: bool,
        fallback: Option<u16>,
        builder: &mut FrameBuilder<'_>,
    ) {
        let data = self.table.data();
        shake::write(
            &self.active_effects,
            now,
            self.table.camera().window.scale,
            builder,
        );
        let dress = Dress {
            effects: &self.card_effects,
            badges: &self.badges,
            marks: &|on, look| {
                marks::look(&data.light, &self.lit, on, now, look);
                if self.focused == Some(Focused::Subject(on)) {
                    look.state |= StateBits::FOCUSED;
                }
            },
            pointer: &|slot, camera, look| {
                crate::pointer::look(&self.pointer, slot, (now, camera), &data.pointer, look);
            },
            jostle: shake::jostle(&self.active_effects, now, builder.tier()),
            now,
            pile_names: &self.pile_names,
            focused_pile: match self.focused {
                Some(Focused::Pile(index)) => Some(index),
                _ => None,
            },
            tabletop: self.tabletop.or(fallback),
            hands_hidden: !show_hands,
        };
        let revealed = self.lit.open().iter().filter_map(|open| match open.span {
            Span::Revealed { slot, .. } if open.ends.is_none() => Some((slot, open.begins)),
            _ => None,
        });
        self.table
            .write(shown, motion, &self.faces, &dress, revealed, builder);
    }
}

/// The show as a frame draws it, for the writers of light and effects to ask where things are.
#[derive(Clone, Copy)]
pub struct Scene<'a> {
    show: &'a Show,
    now: u64,
}

impl<'a> Scene<'a> {
    pub(super) fn new(show: &'a Show, now: u64) -> Self {
        Self { show, now }
    }
}

impl Scene<'_> {
    /// Where `subject` was `ago` nanoseconds before the frame's time, on the playing script's
    /// track: at the script's start for a time before it, and where it rests once no script
    /// moves it.
    #[must_use]
    pub fn reach_before(&self, subject: Subject, ago: u64) -> Option<Reach> {
        self.show.reach(subject, self.now.saturating_sub(ago))
    }

    /// The table, for its camera and layout.
    #[must_use]
    pub fn table(&self) -> &Table {
        self.show.table()
    }

    /// The face that carries a prompt mark for a card that shares its touch target.
    pub(crate) fn mark_face(&self, slot: ObjectId) -> Option<ObjectId> {
        let table = self.table();
        table.collapsed_top(slot).or_else(|| {
            if !table.layout().groups_attachments() || table.in_box(usize::from(slot.0)) {
                return None;
            }
            let view = &self.show.shown()?.view;
            let find = |slot| view.objects.iter().find(|object| object.slot == slot);
            host_slot(find(slot)?, find).filter(|&host| has_attachments(view, host))
        })
    }

    /// The pool's shared anchor for mana arriving or leaving, sized for its burst.
    pub(crate) fn pool_reach(&self, side: Side) -> Reach {
        self.hud_reach(self.table().pool_pose(side), type_style::FLOATING_MANA.size)
    }

    fn hud_reach(&self, pose: Pose, half: f32) -> Reach {
        let mut edge = pose;
        self.table()
            .camera()
            .move_in_screen(&mut edge, Vec2::X * half);
        Reach::plain(pose, Vec2::splat(edge.position.distance(pose.position)))
    }

    /// Where an effect's target is `ago` nanoseconds before the frame's time, with subject
    /// colors and player-anchor sizing resolved at `ago == 0`.
    #[must_use]
    pub fn effect_reach(&self, target: EffectTarget, ago: u64) -> Option<Reach> {
        for side in self.table().layout().regions.sides() {
            if target == EffectTarget::Key(HudAnchor::Pool(side).id()) {
                return Some(self.pool_reach(side));
            }
            if target == game_table::effect::player_counters(side) {
                let pose = self.table().counter_pose(side);
                return Some(self.hud_reach(pose, size::PLAYER_COUNTER_WIDTH / 2.0));
            }
        }
        let side = match target {
            EffectTarget::Label("your-library") => Some(Side::YOU),
            EffectTarget::Label("opponent-library") => Some(Side::OPPONENT),
            _ => None,
        };
        if let Some(side) = side {
            let table = self.table();
            let side = (!table.layout().shape.is_shared()).then_some(side);
            let count = table.pile_count(PileShown::index(side, ZoneName::Library));
            let pose = table.pile_top_pose(side, ZoneName::Library, count);
            return Some(Reach::plain(
                pose,
                table.camera().data.card.size() * 0.5 * pose.scale,
            ));
        }
        let subject = game_table::effect::subject(target)?;
        let mut reach = self.reach_before(subject, ago)?;
        if ago == 0 {
            reach.colors = self.subject_colors(subject);
            reach.settle = self.subject_settle(subject);
            reach.emphasized = self.subject_is_mythic(subject);
            if matches!(subject, Subject::Player { .. }) {
                let table = self.table();
                let card = table.camera().data.card;
                let window = reach.pose.scale * card.height / table.layout().hand().height;
                reach.half = table.data().light.player_half_pixels * (window / 900.0);
            }
        }
        Some(reach)
    }

    /// The current record of the object in `slot` at this frame's time: the latest step record
    /// applied by the playing script, else the view before the script, else the view it leads to.
    fn current_object(&self, slot: ObjectId) -> Option<&vellum_protocol::protocol::ObjectView> {
        let playing = self.show.playing.as_ref();
        if let Some(motion) = playing.and_then(|playing| playing.motion(self.now))
            && let Some(object) = motion.record_at(usize::from(slot.0))
        {
            return Some(object);
        }
        record(self.show.shown.as_deref(), slot)
            .or_else(|| playing.and_then(|playing| record(playing.update.as_deref(), slot)))
    }

    /// The subject card's landing-dust size tier and flying variant (`Vfx::Settle`).
    #[must_use]
    pub fn subject_settle(&self, subject: Subject) -> kit_base::data::effect::SettleKind {
        let Subject::Object { slot } = subject else {
            return kit_base::data::effect::SettleKind::Small;
        };
        let Some(object) = self.current_object(slot) else {
            return kit_base::data::effect::SettleKind::Small;
        };
        let flying = object
            .keywords
            .contains(&vellum_protocol::protocol::Keyword::Flying);
        let mana_value = object
            .name
            .as_deref()
            .and_then(|name| self.show.faces.mana_value(name));
        game_art::faces::landing_kind(mana_value, flying)
    }

    /// The subject card's tint. Cards revealed during playback use the script's current record,
    /// falling back to the final view when the current record has no name yet.
    #[must_use]
    pub fn subject_colors(&self, subject: Subject) -> kit_base::data::effect::SubjectColors {
        let Subject::Object { slot } = subject else {
            return kit_base::data::effect::SubjectColors::NONE;
        };
        let leads_to = self
            .show
            .playing
            .as_ref()
            .and_then(|playing| record(playing.update.as_deref(), slot));
        let Some(object) = self
            .current_object(slot)
            .filter(|object| object.name.is_some())
            .or(leads_to)
        else {
            return kit_base::data::effect::SubjectColors::NONE;
        };
        let name = object.name.as_deref().unwrap_or("");
        let (listed, _) = self.show.faces.listed_board_of(object, name);
        let Some(face) = listed else {
            return kit_base::data::effect::SubjectColors::NONE;
        };
        face.effect_colors()
    }

    /// Whether the subject card is a mythic rare (`"emphasized_only"` layers on `settle`).
    #[must_use]
    pub fn subject_is_mythic(&self, subject: Subject) -> bool {
        let Subject::Object { slot } = subject else {
            return false;
        };
        let Some(object) = self.current_object(slot) else {
            return false;
        };
        object
            .name
            .as_deref()
            .is_some_and(|name| self.show.faces.is_mythic(name))
    }
}

impl Scene<'_> {
    /// Registers the life totals' screen boxes at the positions shared with the HUD.
    pub(super) fn register_light_targets(&self, builder: &mut FrameBuilder<'_>) {
        let table = self.table();
        let height = table.camera().window.size.height;
        let life = table.layout().play.life;
        let mut half = table.data().light.player_half_pixels * (height / 900.0);
        if let Some(diameter) = life.mark_minimum {
            half = half.max(Vec2::splat(diameter * 0.5));
        }
        let pager = table.layout().pager;
        for side in table.layout().regions.sides() {
            // The phone pager shows an opponent as a badge in its strip, which a line to the
            // player ends at, whole.
            if let Some(badge) = pager.and_then(|pager| pager.badges.get(side).copied())
                && side != Side::YOU
            {
                let half = Vec2::new(badge.width, badge.height) / 2.0;
                let centre = Vec2::new(badge.x, badge.y) + half;
                builder.anchor_node(orb::target_id(side), AnchorBox { centre, half }.rect());
                continue;
            }
            let centre =
                table.life_centre(side) + Vec2::Y * orb::face_offset(side) * life.orb_scale;
            builder.anchor_node(orb::target_id(side), AnchorBox { centre, half }.rect());
        }
    }

    /// Resolves a decoration's target after the table has drawn it, including any move
    /// into a viewer, a hand lift, or an effect that changed its pose.
    pub(crate) fn light_target(
        &self,
        subject: Subject,
        builder: &FrameBuilder<'_>,
    ) -> Option<LightTarget> {
        let subject = self.paged(subject);
        let id = light_target_id(subject);
        let camera = self.table().camera();
        if matches!(subject, Subject::Player { .. }) {
            let bounds = builder.endpoint(Endpoint::Node(id))?;
            let hand = self.table().layout().hand();
            let size = camera.window.size;
            let ndc = bounds.centre / Vec2::new(size.width, size.height) * Vec2::new(2.0, -2.0)
                + Vec2::new(-1.0, 1.0);
            let pose = camera.screen_pose(ndc, hand.depth, Quat::IDENTITY, hand.height);
            let half =
                bounds.half * (pose.scale * camera.data.card.height / hand.height / size.height);
            return Some(LightTarget {
                id,
                bounds,
                reach: Reach::plain(pose, half),
                element: None,
                band: PaintBand::Table,
                moving: false,
            });
        }
        let (index, node) = builder.anchor_element(&NodeRef::Id(id))?;
        let pose = node.pose?;
        Some(LightTarget {
            id,
            bounds: AnchorBox::around(node.corners),
            reach: Reach::plain(pose, camera.data.card.half() * pose.scale),
            element: Some((index, node)),
            band: builder.node_band(index),
            moving: node.state.has(StateBits::MOVING) || node.state.has(StateBits::HELD),
        })
    }

    /// The subject a line to `subject` ends at: on the phone pager, a line to a card on the
    /// board of an opponent the table does not show ends at that opponent's badge, and so is
    /// a line to the player. Any other subject is itself.
    fn paged(&self, subject: Subject) -> Subject {
        let layout = self.table().layout();
        let Subject::Object { slot } = subject else {
            return subject;
        };
        if layout.pager.is_none() {
            return subject;
        }
        let Some(object) = self.current_object(slot) else {
            return subject;
        };
        let side = match object.zone {
            ZoneName::Battlefield => object.controller,
            ZoneName::Stack => return subject,
            _ => object.zone_side.unwrap_or(object.owner),
        };
        if side == Side::YOU || layout.shows(side) {
            subject
        } else {
            Subject::Player { player: side }
        }
    }

    /// A line can follow a card or ability scrolled out of view. Register its layout
    /// box as a target even when the table had no draw records for it.
    pub(crate) fn line_target(
        &self,
        subject: Subject,
        builder: &mut FrameBuilder<'_>,
    ) -> Option<LightTarget> {
        if let Some(target) = self.light_target(subject, builder) {
            return Some(target);
        }
        let subject = self.paged(subject);
        let id = light_target_id(subject);
        let reach = self.show.reach(subject, self.now)?;
        let target = Endpoint::Node(id);
        if builder.endpoint(target).is_none() {
            let corners = self.table().camera().card_corners(reach.pose.transform());
            builder.anchor_node(id, AnchorBox::around(corners).rect());
        }
        Some(LightTarget {
            id,
            bounds: builder.endpoint(target)?,
            reach,
            element: None,
            band: PaintBand::Table,
            moving: self.track_moving(subject),
        })
    }

    /// Whether the track is moving a target that has no draw records.
    fn track_moving(&self, subject: Subject) -> bool {
        let Some(playing) = self
            .show
            .playing
            .as_ref()
            .filter(|playing| playing.update.is_some())
        else {
            return false;
        };
        let track = match subject {
            Subject::Object { slot } => playing.compiled.tracks.get(usize::from(slot.0)),
            Subject::Ability { id } => ability_track(&playing.compiled.ability_tracks, id),
            Subject::Player { .. } => None,
        };
        track.is_some_and(|track| track.moving(playing.clock(self.now)))
    }

    /// Which way across the table `subject`'s controller faces, on the screen: -1 up it for the
    /// viewer's, 1 down it for the opponent's. An ability is the viewer's way; a player or a
    /// card in a pile (graveyard, exile, library) faces neither way (0), so arrows to it arch
    /// over the table instead of approaching from in front of a battlefield row.
    #[must_use]
    pub fn toward(&self, subject: Subject) -> f32 {
        match subject {
            Subject::Object { slot } => {
                let object = self.current_object(slot);
                if object.is_some_and(|object| {
                    matches!(
                        object.zone,
                        vellum_protocol::protocol::ZoneName::Graveyard
                            | vellum_protocol::protocol::ZoneName::Exile
                            | vellum_protocol::protocol::ZoneName::Library
                    )
                }) {
                    return 0.0;
                }
                if object.is_some_and(|object| object.controller != Side::YOU) {
                    1.0
                } else {
                    -1.0
                }
            }
            Subject::Ability { .. } => -1.0,
            Subject::Player { .. } => 0.0,
        }
    }
}

/// The scene id the table or the HUD assigns to this subject.
fn light_target_id(subject: Subject) -> ElementId {
    match subject {
        Subject::Object { slot } => ElementId(u32::from(slot.0)),
        Subject::Ability { id } => ability_element(id),
        Subject::Player { player } => orb::target_id(player),
    }
}

/// The frame geometry used to draw a decoration against its scene target.
#[derive(Clone, Copy)]
pub(crate) struct LightTarget {
    pub id: ElementId,
    pub bounds: AnchorBox,
    /// The target's plane in millimetres. Screen boxes are projected to the light plane.
    pub reach: Reach,
    pub element: Option<(u32, Resolved)>,
    pub band: PaintBand,
    pub moving: bool,
}

/// The record of the object in `slot` in `update`'s view, if it has one.
fn record(
    update: Option<&vellum_protocol::GameUpdate>,
    slot: vellum_protocol::protocol::ObjectId,
) -> Option<&vellum_protocol::protocol::ObjectView> {
    update?.view.objects.get(usize::from(slot.0))
}
