//! Drawing for game objects that appear as cards.

use kit_base::pose::Pose;
use kit_frame::frame::{
    Band, Draw, ElementId, FrameBuilder, PaintBand, Resolved, Role, ScreenClip, StateBits,
};
use kit_fx::effects;
use kit_ui::input::FaceSize;
use vellum_protocol::prompt::ShapeBody;
use vellum_protocol::protocol::{ObjectId, ObjectView, PlayerView, Status, ZoneName};
use vellum_protocol::script::Subject;

use super::face::{face_of, kept_face};
use super::{SceneObject, Table};
use crate::faces::Faces;
use crate::table::labels::{COPY_NOTE, FACE_NOTE, OVERLAPPED, PHASED_OUT, PICKED, TAPPED};
use crate::table::look::{Dress, Look};
use crate::table::{Place, badges, hands, own};

/// A card to write: its object, its current record, whether it is under way with its state
/// bits, and the pose of a box that holds it with whether it rests in its slot.
type Drawn<'a> = (
    &'a SceneObject,
    &'a ObjectView,
    (bool, u32),
    (Option<Pose>, bool, (bool, Option<u64>)),
);

/// Dim a card the tray shows for inspection but the hand choice cannot take.
fn dim_unavailable_hand_pick(slot: ObjectId, view: &PlayerView, look: &mut Look) {
    if let Status::Deciding { decision } = &view.status
        && decision
            .prompt
            .from
            .is_some_and(|lies| lies.zone == ZoneName::Hand)
        && let ShapeBody::Pick { blocked, .. } = &decision.prompt.body
        && blocked.contains(&slot)
    {
        let dim = kit_base::tokens::ratio::WAY_DISABLED_BRIGHTNESS;
        look.tint = [(f32::from(u8::MAX) * dim).round() as u8; 3];
    }
}

impl Table {
    /// Writes the resolved element and the draw record of the card in `slot`: `object` as
    /// `view` shows it, with its motion in `state`. `under_way` controls its shadow. Its face
    /// comes from `faces`, its back from layer
    /// `back`, and how it looks is changed by `dress`. `shown_view` is the view the table shows
    /// before the script, whose face a `cover` shows until half way; `waiting` is `pressable`'s.
    pub(super) fn write_card(
        &self,
        slot: usize,
        (object, shown, (under_way, mut state), (held_at, landed, left_stack)): Drawn<'_>,
        (shown_view, faces): (&PlayerView, &Faces),
        (back, dress, waiting): (u16, &Dress<'_>, bool),
        builder: &mut FrameBuilder,
    ) {
        let name = shown.name.as_deref().unwrap_or("");
        let resting = self.objects.cards.get(slot).copied().flatten();
        let earlier = resting.map(|r| &shown_view.objects[r.view_index as usize]);
        let face_record = kept_face(shown, earlier).unwrap_or(shown);
        let (listed, face) =
            faces.listed_board_of(face_record, face_record.name.as_deref().unwrap_or(""));
        if object.tapped {
            state |= TAPPED;
        }
        if object.pose.turn > 0.5 {
            state |= StateBits::FACE_DOWN;
        }
        state |= u32::from(shown.phased_out) * PHASED_OUT;
        state |=
            u32::from(shown.hidden_pick && shown.owner == vellum_protocol::protocol::Side::YOU)
                * PICKED;
        state |= u32::from(object.overlapped) * OVERLAPPED;
        // The desktop hand and stack show the full frame. The phone uses the board frame
        // (`scanOrFrame` in `ui/src/mobile/faces.tsx`).
        let full = (matches!(face_record.zone, ZoneName::Hand | ZoneName::Stack)
            && self.layout.style.full_card_faces)
            .then(|| faces.full_layers_of_object(face_record))
            .flatten();
        // A copy beneath the top card peeks out too little to be pressed by itself.
        // A pile is pressed through its top card. The tray makes only its own cards pressable.
        let interactive = state & StateBits::FACE_DOWN == 0
            && object.copies > 0
            && !name.is_empty()
            && self.pressable(slot, object.place, waiting)
            && !self.layout.too_small_to_press(object.place);
        let mut look = Look::new(object.pose, face, full, state, interactive);
        let on = Subject::Object {
            slot: ObjectId(u16::try_from(slot).expect("slots are u16")),
        };
        let earlier_face = || {
            self.objects
                .cards
                .get(slot)
                .copied()
                .flatten()
                .map_or(face, |resting| {
                    face_of(faces, &shown_view.objects[resting.view_index as usize])
                })
        };
        // A card shown in a box (`held_at`) is drawn there, and its effects at the place
        // the table holds it.
        let effects_on_card = if held_at.is_some() {
            &[]
        } else {
            dress.effects
        };
        let effects = &self.data.effects;
        let target = crate::effect::target(on);
        effects::card::look_with_face(
            builder.tier(),
            effects_on_card,
            target,
            dress.now,
            earlier_face,
            &mut look,
        );
        (dress.marks)(on, &mut look);
        if self.in_tray(slot) {
            dim_unavailable_hand_pick(shown.slot, shown_view, &mut look);
        }
        (dress.pointer)(slot, &self.camera, &mut look);
        let (jolt, at) = (
            (dress.jostle, &self.data.shown.jolt),
            (&self.layout, &self.camera),
        );
        hands::jostle(&mut look, (slot, object.place), jolt, at);
        let held = held_at.map_or(look, |pose| Look { pose, ..look });
        let at = self.write_look(
            name,
            (
                ElementId(u32::try_from(slot).expect("slots are u16")),
                Role::Card,
                object.copies,
            ),
            object.place,
            &look,
            back,
            builder,
        );
        effects::card::write(effects, dress.effects, target, dress.now, &held, builder);
        self.write_shadow((Some(slot), object.place), &look.pose, under_way, builder);
        let band = builder.node_band(at);
        let mythic = self.mythic(name, listed, left_stack, faces);
        own::write_any(
            (slot, shown, landed, mythic),
            (&look, &self.data.own),
            &self.fights,
            (dress.now, band),
            builder,
        );
        if let Some(really) = shown.really.as_deref() {
            builder.annotate(at, COPY_NOTE, really);
        }
        let on = self.badges_on(&look, band);
        let note = (dress.badges).write((shown, listed, object.copies), &on, builder);
        if let Some(note) = note {
            builder.annotate(at, FACE_NOTE, note);
        }
        builder.clear_owner();
    }

    /// The badges share the card's paint band, matching `own::write`.
    pub(super) fn badges_on(&self, look: &Look, band: PaintBand) -> badges::On {
        badges::On {
            pose: look.pose,
            band: band.records(Band::TableMarks),
            opacity: look.pose.opacity,
            show_copy_label: self.layout.style.show_copy_labels,
        }
    }

    /// Writes the resolved element and the draw record of a card named `name` with this `id`
    /// and `role`, resting at `place` and drawn as `look` says, with its back from layer `back`.
    /// Returns the element's index in `Frame::resolved`.
    pub(in crate::table) fn write_look(
        &self,
        name: &str,
        (id, role, copies): (ElementId, Role, u64),
        place: Place,
        look: &Look,
        back: u16,
        builder: &mut FrameBuilder,
    ) -> u32 {
        let transform = look.pose.transform();
        let slot = id.0 as usize;
        let boxed = role == Role::Card && self.in_box(slot);
        let shown = role == Role::Card && (boxed || self.in_tray(slot));
        let clip = if look.state & StateBits::HELD != 0 {
            None
        } else if boxed {
            self.shown_clip(slot, look.state & StateBits::RAISED != 0)
        } else if shown {
            self.tray_clip(slot).map(|rect| ScreenClip::cut(rect, None))
        } else {
            None
        };
        let at = builder.resolved(
            name,
            Resolved {
                id,
                parent: u32::MAX,
                role,
                name: kit_frame::frame::NameRef::default(),
                place: place.into(),
                pose: Some(look.pose),
                corners: self.camera.card_corners(transform),
                depth: self.camera.depth(look.pose.position),
                opacity: look.pose.opacity,
                clip: clip.map(|clip| clip.bounds),
                interactive: look.interactive,
                state: StateBits(look.state | if shown { StateBits::SHOWN } else { 0 }),
                face: look.face,
                count: copies,
                annotations: Default::default(),
            },
        );
        let opacity = (look.pose.opacity.clamp(0.0, 1.0) * f32::from(u8::MAX)).round() as u8;
        let [red, green, blue] = look.tint;
        // The full-size face, once it has landed, or the board-size one enlarged.
        let (size, layer, back) = match (look.face, look.full) {
            (Some(_), Some([full, full_back])) => (FaceSize::Full, full, full_back),
            (face, _) => (FaceSize::Board, face.unwrap_or(0), back),
        };
        // A fading, dissolving or whitening card blends among its own marks so they stay
        // visible and the records beneath it show through.
        // Cards held in a box (`table::shown`) or tray (`prompts::screen`) draw over the
        // flat layer.
        let resting = if opacity == 255 && look.dissolve <= 0.0 && look.whiten <= 0.0 {
            Band::Opaque
        } else if look.pose.position.z < self.data.light.on_table_below {
            Band::TableMarks
        } else {
            Band::RaisedMarks
        };
        let scissor = clip
            .and_then(|clip| builder.screen_clip(clip, self.camera.window.scale))
            .unwrap_or(0);
        builder.draw_card(
            at,
            resting,
            Draw::card(
                transform,
                [red, green, blue, opacity],
                size,
                layer,
                back,
                look.dissolve,
                look.whiten,
            )
            .with_clip(scissor),
        );
        at
    }
}
