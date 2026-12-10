//! The card inspector and the refusal currently shown under it.

use game_table::table::Place;
use game_table::words::Words;
use game_table::{faces::FaceList, profiles::Profile};
use kit_frame::frame::{Anchor, ElementId, Frame, Role, StateBits};
use kit_scene::{Context, Feature, StateUpdate};
use kit_ui::element::{Element, FloatId, floats};
use kit_ui::input::{FaceId, Rect};
use kit_ui::layout::{FloatLook, Layer};
use std::convert::Infallible;
use vellum_protocol::DecisionId;
use vellum_protocol::prompt::{PromptView, Purpose};
use vellum_protocol::protocol::{
    CastDuration, ObjectId, PlayerView, RefusalView, Refused, Side, ZoneName,
};

mod view;
pub use view::*;

/// The inspector’s last layout and any card the player pinned.
#[derive(Debug, Default)]
pub struct Inspector {
    /// The card it shows, as it was last laid out.
    shown: Option<Inspected>,
    /// The life orb whose protection tip is shown.
    player: Option<Side>,
    /// The card the pointer was over when it last looked, which it may not read.
    judged: Option<ObjectId>,
    /// The card a finger tapped or held on to show it whole, until the next touch
    /// (`Client::card_tapped`). It is shown in place of the card under the pointer.
    pinned: Option<ObjectId>,
    /// The view or prompt changed since it was last laid out.
    due: bool,
    /// The click the open decision last refused, whose reason the inspector shows
    /// (`refusal`).
    refusal: Option<Refusal>,
    /// When the refusal's word under the permanent that forbade the click goes, while it shows.
    notice_until: Option<u64>,
    /// The boxes of the controls the inspected card's inspector keeps clear of
    /// (`Inspected::controls`), gathered again on every frame into the same buffer, so that a
    /// still frame allocates nothing.
    controls: Vec<Rect>,
}

/// Changes to which card the inspector reads.
#[derive(Clone, Debug, PartialEq)]
pub enum Message {
    Invalidate,
    Pin(Option<ObjectId>),
    Refused(DecisionId, Refused),
}

pub enum Inputs<'a> {
    Card(Box<CardInputs<'a>>),
    Refusal(&'a Words),
}

#[derive(PartialEq)]
pub enum ViewKey {
    Card(Box<CardKey>),
    Refusal,
}

impl Feature for Inspector {
    const SOURCE: &'static str = file!();

    type State = Self;
    type Message = Message;
    type Inputs<'a> = Inputs<'a>;
    type ViewKey = ViewKey;
    type Command = Infallible;
    type Request = Infallible;

    fn update(
        state: &mut Self,
        message: &Message,
        _: &mut Context<'_, Infallible, Infallible>,
    ) -> bool {
        match message {
            Message::Invalidate => state.due = true,
            Message::Pin(slot) if *slot != state.pinned => {
                state.pinned = *slot;
                state.due = true;
            }
            Message::Pin(_) => return false,
            Message::Refused(decision, refused) => {
                state.refusal = Some(Refusal {
                    decision: *decision,
                    refused: refused.clone(),
                    said: true,
                    before_hover_refresh: true,
                    notice_until: None,
                    notice_done: false,
                });
                state.due = true;
            }
        }
        true
    }

    fn view_key(_: &Self, input: &Inputs<'_>) -> ViewKey {
        match input {
            Inputs::Card(card) => ViewKey::Card(Box::new(card.key())),
            Inputs::Refusal(_) => ViewKey::Refusal,
        }
    }

    fn view(_: &Self, input: Inputs<'_>) -> Element {
        match input {
            Inputs::Card(card) => view::inspector(&card),
            Inputs::Refusal(words) => view::notice(words),
        }
    }
}

impl super::FloatFeature for Inspector {
    fn floats() -> impl Iterator<Item = FloatId> {
        [floats::INSPECTOR, floats::REFUSAL].into_iter()
    }
}

/// Uses the last frame's hovered card to update the inspector's float when needed.
pub struct Draw<'a> {
    pub layer: &'a mut Layer,
    pub frame: &'a Frame,
    pub faces: &'a FaceList,
    pub profile: Profile<'a>,
    pub view: Option<&'a PlayerView>,
    pub prompt: Option<&'a PromptView>,
    pub decision: Option<DecisionId>,
    pub hovered: Option<ObjectId>,
    pub protected_player: Option<Side>,
    pub until: Option<u64>,
    pub words: &'a Words,
}

impl StateUpdate<Inspector> for Draw<'_> {
    type Output = [Option<FaceId>; 2];

    fn apply(self, state: &mut Inspector) -> (bool, Self::Output) {
        state.observe(self.hovered, self.until);
        let mut inspected = self.view.and_then(|view| {
            state.inspected_now(self.frame, (view, self.faces), self.prompt, self.decision)
        });
        if let Some(inspected) = &mut inspected
            && !inspected.permission_tip
        {
            inspected.controls = gather_controls(&mut state.controls, self.frame, self.layer);
        }
        let player = self.protected_player.filter(|_| inspected.is_none());
        let player_changed = state.player != player || (player.is_some() && state.due);
        state.player = player;
        if !state.refresh(inspected) && !player_changed {
            return (false, [None, None]);
        }
        if let Some(inspected) = state.shown().filter(|shown| shown.permission_tip) {
            view::show_permission_tip(self.layer, self.profile, inspected, self.words);
            return (true, [None, None]);
        }
        if let Some((inspected, mut inputs)) =
            state.shown().zip(self.view).and_then(|(inspected, view)| {
                Some((
                    inspected,
                    CardInputs::new(
                        (inspected, &state.controls),
                        self.profile,
                        view,
                        self.faces,
                        self.words,
                    )?,
                ))
            })
        {
            let area = inputs.area();
            let other = inputs.transformed_from_face();
            self.layer
                .float(floats::INSPECTOR, Some(view::inspector(&inputs)));
            for _ in 0..4 {
                let Some(size) = self.layer.float_size(floats::INSPECTOR) else {
                    break;
                };
                let corner = inputs.corner();
                let rect = Rect {
                    x: corner.x,
                    y: corner.y,
                    width: size.x,
                    height: size.y,
                };
                if !inputs.overlaps_clear(rect, &state.controls) && !inputs.overflows_area(rect) {
                    break;
                }
                let prev = inputs.place();
                if !inputs.replace_for_height(size.y, &state.controls) {
                    break;
                }
                let next = inputs.place();
                if next.panel_width.to_bits() != prev.panel_width.to_bits()
                    || next.on_left != prev.on_left
                {
                    self.layer
                        .float(floats::INSPECTOR, Some(view::inspector(&inputs)));
                }
            }
            let corner = clamp_to_area(
                inputs.corner(),
                self.layer.float_size(floats::INSPECTOR),
                area,
            );
            let corner = avoid_controls(
                corner,
                self.layer.float_size(floats::INSPECTOR),
                area,
                &state.controls,
            );
            // A focused hand card rises after this frame. The inspector's chosen screen
            // position must not follow the card over the log toggle as the hand animates.
            self.layer.set_float_look(
                floats::INSPECTOR,
                FloatLook {
                    point: corner,
                    ..FloatLook::default()
                },
            );
            (true, [Some(inspected.face), other])
        } else if let Some(side) = player {
            view::show_player_protection(self.layer, self.profile, side);
            (true, [None, None])
        } else {
            self.layer.float(floats::INSPECTOR, None);
            (true, [None, None])
        }
    }
}

/// Clamps a float's top-left `corner` so that a box of `size` stays inside `area` where it fits.
fn clamp_to_area(corner: glam::Vec2, size: Option<glam::Vec2>, area: Rect) -> glam::Vec2 {
    let Some(size) = size else {
        return corner;
    };
    let max_x = (area.x + area.width - size.x).max(area.x);
    let max_y = (area.y + area.height - size.y).max(area.y);
    glam::Vec2::new(corner.x.clamp(area.x, max_x), corner.y.clamp(area.y, max_y))
}

/// Nudges a laid-out float's `corner` upward inside `area` when its full box (`size`) reaches
/// down into a control in `controls`, such as the Next button at the bottom right.
fn avoid_controls(
    corner: glam::Vec2,
    size: Option<glam::Vec2>,
    area: Rect,
    controls: &[Rect],
) -> glam::Vec2 {
    let corner = clamp_to_area(corner, size, area);
    let Some(size) = size else {
        return corner;
    };
    let overlaps = |c: &Rect, top: f32| {
        c.x < corner.x + size.x
            && c.x + c.width > corner.x
            && c.y < top + size.y
            && c.y + c.height > top
    };
    let margin = kit_base::tokens::space::S;
    let mut y = corner.y;
    loop {
        let hit = controls
            .iter()
            .filter(|c| overlaps(c, y) && c.y > y)
            .map(|c| c.y)
            .reduce(f32::min);
        let Some(top) = hit else {
            return glam::Vec2::new(corner.x, y);
        };
        let next_y = top - margin - size.y;
        if next_y < area.y
            || controls
                .iter()
                .any(|c| overlaps(c, next_y) && c.y <= next_y)
        {
            return glam::Vec2::new(corner.x, y);
        }
        y = next_y;
    }
}

/// Shows the temporary refusal notice at the permanent causing the timing restriction.
pub struct RefusalNotice<'a> {
    pub layer: &'a mut Layer,
    pub anchor: Option<Anchor>,
    pub now: u64,
    pub words: &'a Words,
}

impl StateUpdate<Inspector> for RefusalNotice<'_> {
    type Output = Option<u64>;

    fn apply(self, state: &mut Inspector) -> (bool, Self::Output) {
        let until = state.refusal_until(self.anchor.is_some(), self.now);
        let shown = until.and(self.anchor);
        self.layer.float(
            floats::REFUSAL,
            shown
                .as_ref()
                .map(|_| Inspector::view(state, Inputs::Refusal(self.words))),
        );
        if let Some(anchor) = shown {
            self.layer
                .anchor_float(floats::REFUSAL, anchor, FloatLook::default());
        }
        (false, until)
    }
}

impl Inspector {
    fn observe(&mut self, hovered: Option<ObjectId>, until: Option<u64>) {
        self.judged = hovered;
        self.notice_until = until;
        if let Some(refusal) = &mut self.refusal
            && !std::mem::take(&mut refusal.before_hover_refresh)
            && refusal.said
            && hovered != Some(refusal.refused.slot)
        {
            refusal.said = false;
            self.due = true;
        }
    }

    #[must_use]
    pub fn shown(&self) -> Option<&Inspected> {
        self.shown.as_ref()
    }

    #[must_use]
    pub fn pinned(&self) -> bool {
        self.pinned.is_some()
    }

    #[must_use]
    pub fn pinned_slot(&self) -> Option<ObjectId> {
        self.pinned
    }

    #[must_use]
    pub fn needs_frame(&self, hovered: Option<ObjectId>) -> bool {
        self.due || self.judged != hovered
    }

    #[must_use]
    pub fn notice_until(&self) -> Option<u64> {
        self.notice_until
    }

    /// Returns whether the float needs updating after a change of inputs.
    fn refresh(&mut self, inspected: Option<Inspected>) -> bool {
        if self.shown == inspected && !self.due {
            return false;
        }
        self.due = false;
        let changed = self.shown.is_some() || inspected.is_some();
        self.shown = inspected;
        changed
    }

    fn refusal_of(&self, slot: ObjectId, decision: Option<DecisionId>) -> Option<&RefusalView> {
        let refusal = self.refusal.as_ref()?;
        (refusal.said && Some(refusal.decision) == decision && refusal.refused.slot == slot)
            .then_some(&refusal.refused.reason)
    }

    #[must_use]
    pub fn timing_permanent(&self, decision: DecisionId) -> Option<ObjectId> {
        let refusal = self
            .refusal
            .as_ref()
            .filter(|refusal| refusal.decision == decision)?;
        match refusal.refused.reason {
            RefusalView::Timing { by } => by,
            _ => None,
        }
    }

    /// Starts the refusal notice's timer once the permanent can be seen.
    fn refusal_until(&mut self, visible: bool, now: u64) -> Option<u64> {
        let refusal = self
            .refusal
            .as_mut()
            .filter(|refusal| visible && !refusal.notice_done)?;
        let until = *refusal.notice_until.get_or_insert(now + NOTICE);
        refusal.notice_done = now >= until;
        (!refusal.notice_done).then_some(until)
    }

    /// The card the inspector shows now, from the last frame: the card a finger asked to see
    /// (`Inspector::pinned`), or else the hovered card, at rest and not held, on the game screen
    /// or the manual table's with no sheet open, when it is one the web interface's `Controls`
    /// inspects. A card in the viewer's hand rises in the fan to be read instead, unless it is
    /// face down or its click was just refused; a finger, which raises no card, sees it whole. An
    /// exiled card in the fan can show a permission tip beside its raised face. A
    /// face-down card shows its face only to a viewer who knows it, whose view names it (UI
    /// Conventions, "Inspecting a face-down manual card"): one with no name has no face to find.
    fn inspected_now(
        &self,
        frame: &Frame,
        (view, faces): (&PlayerView, &FaceList),
        prompt: Option<&PromptView>,
        decision: Option<DecisionId>,
    ) -> Option<Inspected> {
        let pinned = self.pinned;
        let slot = pinned.or(self.judged)?;
        let id = ElementId(u32::from(slot.0));
        let element = (frame.resolved.iter())
            .find(|element| element.role == Role::Card && element.id == id)?;
        // A shared-deck table (Dandân) keeps one library, graveyard and exile for both
        // players, whose cards have a pile's place and no side.
        let (zone, side) = match Place::in_frame(element.place)? {
            Place::Card { zone, side, .. } => (zone, Some(side)),
            Place::SharedPile(zone) => (zone, None),
            Place::Layer | Place::Revealed => return None,
        };
        let face_down = element.state.has(StateBits::FACE_DOWN);
        let refusal = self.refusal_of(slot, decision).cloned();
        let object = view.objects.iter().find(|object| object.slot == slot);
        let permission_tip = zone == ZoneName::Hand
            && pinned.is_none()
            && refusal.is_none()
            && !face_down
            && object.is_some_and(|object| {
                object.zone == ZoneName::Exile
                    && object.exile_permission == Some(CastDuration::EndOfTurn)
            });
        let read = match zone {
            ZoneName::Battlefield | ZoneName::Stack => true,
            ZoneName::Hand => {
                side == Some(Side::YOU)
                    && (face_down || pinned.is_some() || refusal.is_some() || permission_tip)
            }
            ZoneName::Graveyard | ZoneName::Exile | ZoneName::Library => {
                element.state.has(StateBits::SHOWN) && !face_down
            }
            _ => false,
        };
        if !read || element.state.has(StateBits::MOVING) || element.state.has(StateBits::HELD) {
            return None;
        }
        let name = frame.name(element.name);
        // The card's printing, when its object has one, has the art the table drew it with.
        let face = object
            .and_then(|object| faces.find_object(object))
            .or_else(|| faces.find(name))?;
        let card_x =
            || element.corners.iter().map(|corner| corner.x).sum::<f32>() / f32::from(4_u8);
        let (x, origin, targets) = if permission_tip {
            // Keep the side chosen when hover began. The anchor follows the card's rise
            // without laying out the tooltip again.
            let x = self
                .shown
                .as_ref()
                .filter(|shown| shown.permission_tip && shown.slot == slot)
                .map_or_else(card_x, |shown| shown.x);
            (x, glam::Vec2::ZERO, Vec::new())
        } else {
            let bounds = kit_scene::hit::bounds(element);
            (
                card_x(),
                glam::Vec2::new(bounds.x, bounds.y),
                marked(prompt, frame),
            )
        };
        Some(Inspected {
            slot,
            face,
            x,
            origin,
            targets,
            controls: 0,
            refusal,
            permission_tip,
        })
    }
}

/// Gathers into `boxes` the boxes of the live flat-layer controls and readouts that the inspector
/// would cover or overlap, such as a pile viewer's close button, a card browser's "View Battlefield"
/// toggle, a step of the phase bar, a prompt button like Next, or the FPS monitor float, and
/// returns a hash of them that says when they change.
///
/// Only controls still present in `layer` are included, so a panel that closed in this frame (such
/// as the game log) does not block placement with its previous frame's box. For a control the last
/// frame already drew, its visible (clipped) box is used; for one opening in this frame or waiting
/// for the table, its rest layout box is used.
fn gather_controls(boxes: &mut Vec<Rect>, frame: &Frame, layer: &Layer) -> u64 {
    boxes.clear();
    layer.live_controls(floats::INSPECTOR, |id, rest| {
        let rect = (frame.resolved.iter())
            .find(|element| {
                element.id == id
                    && element.place == kit_frame::frame::Place::Layer
                    && element.interactive
            })
            .map_or(rest, |element| {
                kit_scene::hit::visible_bounds(element)
                    .unwrap_or_else(|| kit_scene::hit::bounds(element))
            });
        boxes.push(rect);
    });
    if let Some(monitor) = layer.float_rect(floats::FRAME_RATES) {
        boxes.push(monitor);
    }
    let mut hash = std::hash::DefaultHasher::new();
    for rect in boxes.iter() {
        for value in [rect.x, rect.y, rect.width, rect.height] {
            std::hash::Hasher::write_u32(&mut hash, value.to_bits());
        }
    }
    std::hash::Hasher::finish(&hash)
}

/// Priority marks actions the player can take. Those marks need no space
/// around them when the inspector opens, unlike the targets of a choice.
fn keep_clear_for_prompt(prompt: Option<&PromptView>) -> bool {
    prompt.is_some_and(|prompt| !prompt.is(Purpose::Priority))
}

/// The boxes marked by a prompt that is actually asking the player to pick a card.
fn marked(prompt: Option<&PromptView>, frame: &Frame) -> Vec<Rect> {
    if !keep_clear_for_prompt(prompt) {
        return Vec::new();
    }
    let marks = StateBits::ELIGIBLE | StateBits::TARGET | StateBits::SELECTED;
    (frame.resolved.iter())
        .filter(|element| {
            element.role == Role::Card
                && element.state.0 & marks != 0
                && matches!(
                    Place::in_frame(element.place),
                    Some(Place::Card {
                        zone: ZoneName::Battlefield,
                        ..
                    })
                )
        })
        .map(|element| {
            let (mut left, mut top) = (f32::INFINITY, f32::INFINITY);
            let (mut right, mut bottom) = (f32::NEG_INFINITY, f32::NEG_INFINITY);
            for corner in element.corners {
                left = left.min(corner.x);
                top = top.min(corner.y);
                right = right.max(corner.x);
                bottom = bottom.max(corner.y);
            }
            Rect {
                x: left,
                y: top,
                width: right - left,
                height: bottom - top,
            }
        })
        .collect()
}

/// How long the word at the permanent that forbids a click stays, in nanoseconds: the web's
/// `NOTICE_MS` of 1,800 ms.
const NOTICE: u64 = 1_800_000_000;

/// The click the open decision last refused.
#[derive(Debug)]
struct Refusal {
    /// The decision that refused it: a later decision says its own.
    decision: DecisionId,
    refused: Refused,
    /// Whether the pointer has stayed on the refused card since the click, which keeps the
    /// reason under its inspector.
    said: bool,
    /// The first frame after a click still reads the previous frame's hovered card.
    before_hover_refresh: bool,
    /// When the word at the permanent named by a timing refusal goes, once a frame has shown
    /// it: `None` until then.
    notice_until: Option<u64>,
    /// Whether the word has gone.
    notice_done: bool,
}
