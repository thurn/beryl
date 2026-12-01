//! What the writers of light and effects are given to ask where things are in a frame, whether
//! they are moving, and which way their controllers face.

use beryl_protocol::protocol::{ObjectId, PlayerView, Side, ZoneName};
use beryl_protocol::script::Subject;

use super::Show;
use game_table::table::{Dress, Motion, Table, ability_track, host_slot};
use glam::{Quat, Vec2};
use kit_frame::frame::{
    AnchorBox, ElementId, Endpoint, FrameBuilder, NodeRef, PaintBand, Resolved, StateBits,
    ability_element,
};
use kit_fx::effects::{Reach, shake};

use crate::art::orb;
use crate::light::{Span, marks};

impl Show {
    /// Draws the table and applies the screen shake before culling its shadows.
    pub(super) fn write_table(
        &self,
        shown: &PlayerView,
        motion: Option<Motion<'_>>,
        now: u64,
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
            marks: &|on, look| marks::look(&data.light, &self.lit, on, now, look),
            pointer: &|slot, camera, look| {
                crate::pointer::look(&self.pointer, slot, (now, camera), &data.pointer, look);
            },
            jostle: shake::jostle(&self.active_effects, now, builder.tier()),
            now,
            tabletop: self.tabletop,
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
            let object = find(slot)?;
            if object.zone != ZoneName::Battlefield {
                return None;
            }
            host_slot(object, find)
        })
    }

    /// Where an effect's target is `ago` nanoseconds before the frame's time, with subject
    /// colors and player-anchor sizing resolved at `ago == 0`.
    #[must_use]
    pub fn effect_reach(&self, target: kit_frame::frame::EffectTarget, ago: u64) -> Option<Reach> {
        for side in [Side::You, Side::Opponent] {
            if target == game_table::effect::player_counters(side) {
                let table = self.table();
                let pose = table.counter_pose(side);
                let mut edge = pose;
                table.camera().move_in_screen(
                    &mut edge,
                    Vec2::X * kit_base::tokens::size::PLAYER_COUNTER_WIDTH / 2.0,
                );
                return Some(Reach {
                    pose,
                    half: Vec2::splat(edge.position.distance(pose.position)),
                    colors: kit_base::data::effect::SubjectColors::NONE,
                    settle: kit_base::data::effect::SettleKind::Small,
                    emphasized: false,
                });
            }
        }
        let side = match target {
            kit_frame::frame::EffectTarget::Label("your-library") => Some(Side::You),
            kit_frame::frame::EffectTarget::Label("opponent-library") => Some(Side::Opponent),
            _ => None,
        };
        if let Some(side) = side {
            let table = self.table();
            let side = (!table.layout().shape.is_shared()).then_some(side);
            let pose = table.pile_top_pose(side, beryl_protocol::protocol::ZoneName::Library, 0);
            return Some(Reach {
                pose,
                half: table.camera().data.card.size() * 0.5 * pose.scale,
                colors: kit_base::data::effect::SubjectColors::NONE,
                settle: kit_base::data::effect::SettleKind::Small,
                emphasized: false,
            });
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
                let window = reach.pose.scale * card.height / table.layout().hand.height;
                reach.half = table.data().light.player_half_pixels * (window / 900.0);
            }
        }
        Some(reach)
    }

    /// The subject card's landing-dust size tier and flying variant (`Vfx::Settle`).
    #[must_use]
    pub fn subject_settle(&self, subject: Subject) -> kit_base::data::effect::SettleKind {
        let Subject::Object { slot } = subject else {
            return kit_base::data::effect::SettleKind::Small;
        };
        let Some(object) = self
            .show
            .shown
            .as_ref()
            .and_then(|shown| shown.view.objects.get(usize::from(slot.0)))
        else {
            return kit_base::data::effect::SettleKind::Small;
        };
        let flying = object
            .keywords
            .contains(&beryl_protocol::protocol::Keyword::Flying);
        let mana_value = object
            .name
            .as_deref()
            .and_then(|name| self.show.faces.mana_value(name));
        game_art::faces::landing_kind(mana_value, flying)
    }

    /// The subject card's colors as a compact bitmask for `"tint": "subject_colors"` VFX layers.
    /// A card the view at rest does not name, such as the opponent's spell cast from a hand
    /// the viewer cannot see, takes its colors from the view the playing script leads to,
    /// where it is face up on the stack or in a graveyard.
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
        let Some(object) = record(self.show.shown.as_deref(), slot)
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
        let Some(object) = self
            .show
            .shown
            .as_ref()
            .and_then(|shown| shown.view.objects.get(usize::from(slot.0)))
        else {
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
        for side in [Side::You, Side::Opponent] {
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
        let id = light_target_id(subject);
        let camera = self.table().camera();
        if matches!(subject, Subject::Player { .. }) {
            let bounds = builder.endpoint(Endpoint::Node(id))?;
            let hand = &self.table().layout().hand;
            let size = camera.window.size;
            let ndc = bounds.centre / Vec2::new(size.width, size.height) * Vec2::new(2.0, -2.0)
                + Vec2::new(-1.0, 1.0);
            let pose = camera.screen_pose(ndc, hand.depth, Quat::IDENTITY, hand.height);
            let half =
                bounds.half * (pose.scale * camera.data.card.height / hand.height / size.height);
            return Some(LightTarget {
                id,
                bounds,
                reach: Reach {
                    pose,
                    half,
                    colors: kit_base::data::effect::SubjectColors::NONE,
                    settle: kit_base::data::effect::SettleKind::Small,
                    emphasized: false,
                },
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
            reach: Reach {
                pose,
                half: camera.data.card.half() * pose.scale,
                colors: kit_base::data::effect::SubjectColors::NONE,
                settle: kit_base::data::effect::SettleKind::Small,
                emphasized: false,
            },
            element: Some((index, node)),
            band: builder.node_band(index),
            moving: node.state.has(StateBits::MOVING) || node.state.has(StateBits::HELD),
        })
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
    /// viewer's, 1 down it for the opponent's, as the web stage's `Reach::toward` has it. An
    /// ability is the viewer's way, as there; a player or a card in a pile (graveyard, exile,
    /// library) faces neither way, so arrows to it arch over the table instead of approaching from
    /// in front of a battlefield row.
    #[must_use]
    pub fn toward(&self, subject: Subject) -> f32 {
        match subject {
            Subject::Object { slot } => {
                let object = self.show.shown.as_ref().and_then(|update| {
                    update
                        .view
                        .objects
                        .iter()
                        .find(|object| object.slot == slot)
                });
                if object.is_some_and(|object| {
                    matches!(
                        object.zone,
                        beryl_protocol::protocol::ZoneName::Graveyard
                            | beryl_protocol::protocol::ZoneName::Exile
                            | beryl_protocol::protocol::ZoneName::Library
                    )
                }) {
                    return 0.0;
                }
                if object.map(|object| object.controller) == Some(Side::Opponent) {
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
    update: Option<&beryl_protocol::GameUpdate>,
    slot: beryl_protocol::protocol::ObjectId,
) -> Option<&beryl_protocol::protocol::ObjectView> {
    update?.view.objects.get(usize::from(slot.0))
}
