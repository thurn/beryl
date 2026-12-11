//! The inspector, which shows the card under the pointer at full size beside the table, with
//! what its face cannot say beneath it: a port of the web interface's `InspectAt` and
//! `inspectorPlace` (`ui/src/game/Inspector.tsx`) and its `Inspect` panel
//! (`ui/src/game/Piles.tsx`), with the state the web's `Look` (`ui/src/game/Look.tsx`) draws on
//! a card on the stack.
//!
//! The client shows it as a float of the flat layer (`floats::INSPECTOR`) rather than as a piece
//! of the game screen, so that it stands over the table whether a prompt is open or not and
//! never moves the prompt bar. It lets the pointer through, as the web's `.inspect` has
//! `pointer-events: none`, so the card under it stays hovered.
//!
//! Its geometry comes from `table.inspector` in the layout profile. The stage here is as tall as the window and as wide as the
//! window's shape makes it, as the tray's is (`table::tray`), and a place on it is turned into
//! logical points of the window.

use game_table::words::Words;
use kit_base::data::profiles::SlotName;
use vellum_messages::Msg;

use glam::Vec2;
use vellum_protocol::protocol::{
    CastDuration, Facing, Keyword, ObjectId, ObjectView, PaidCost, PlayerDesignation, PlayerView,
    RefusalView, Side as SeatSide, StackItem, ZoneName,
};

use game_table::{faces::FaceList, profiles::Profile, table::HudAnchor};
use kit_base::data::Card;
use kit_base::data::profiles::Inspector;
use kit_base::tokens::{color, size, space, type_style};
use kit_frame::frame::{Anchor, ElementId, Role};
use kit_ui::element::{Align, Direction, Element, Shown, column, floats, row, text};
use kit_ui::input::{FaceId, FaceSize, Rect};
use kit_ui::layout::{FloatLook, Layer};
use kit_ui::widgets::tip_label;

/// Shows the player's public protection in the inspector's float.
pub(super) fn show_player_protection(layer: &mut Layer, profile: Profile<'_>, side: SeatSide) {
    let title = PlayerDesignation::ProtectionFromEverything.title();
    // Arena's reminder text at uzg_P976qhc 42:19.5.
    let reminder =
        "A player with protection from everything can't be targeted, dealt damage, or enchanted.";
    let compact = profile.size_class() == kit_base::data::profiles::SizeClass::Compact;
    let mut tip = if compact {
        tip_label(title.to_owned()).name(title)
    } else {
        let mut panel = tip_label(String::new()).width(size::PROTECTION_TIP_WIDTH);
        panel.role = Role::Region;
        panel.text = None;
        panel.style.direction = Direction::Column;
        let inner = size::PROTECTION_TIP_WIDTH - 2.0 * size::TIP_PADDING_X;
        panel
            .child(text(title).style(type_style::TIP).color(color::TEXT))
            .child(
                text(reminder)
                    .style(type_style::TIP)
                    .color(color::TEXT_DIM)
                    .width(inner),
            )
    };
    let units = profile.data().play.life.orb_scale;
    let gap = crate::art::orb::MARK_HALF * units + Vec2::splat(space::S);
    let window = profile.window().size;
    let phase_clearance = size::STEPS_WIDTH / 2.0 + space::S;
    // Put the compact tip away from the battlefield so it clears the targeting question.
    let (align, offset) = match (compact, side) {
        (true, _) if window.width > window.height => (Vec2::new(0.0, 0.5), Vec2::X * gap.x),
        (false, _)
            if window.width / 2.0 >= phase_clearance + size::PROTECTION_TIP_WIDTH + space::S =>
        {
            (Vec2::new(0.0, 0.5), Vec2::X * phase_clearance)
        }
        (true, SeatSide::OPPONENT) | (false, SeatSide::YOU) => {
            (Vec2::new(0.5, 1.0), -Vec2::Y * gap.y)
        }
        (true, SeatSide::YOU) | (false, SeatSide::OPPONENT) => {
            (Vec2::new(0.5, 0.0), Vec2::Y * gap.y)
        }
        _ => unreachable!("two seats"),
    };
    tip.layer_depth = kit_ui::element::LayerDepth::Foreground;
    layer.float(floats::INSPECTOR, Some(tip.passes(true)));
    layer.anchor_float(
        floats::INSPECTOR,
        HudAnchor::Life(side).at(Vec2::ZERO, align, offset),
        FloatLook::default(),
    );
}

/// Shows the play permission above a raised card without opening a second card face.
pub(super) fn show_permission_tip(
    layer: &mut Layer,
    profile: Profile<'_>,
    inspected: &Inspected,
    words: &Words,
) {
    let label = words.format(&Msg::hud_inspector_may_play());
    let half_width = profile.window().size.width / 2.0;
    let mut tip = tip_label(label.clone())
        .name(&label)
        .max_width(half_width)
        .passes(true);
    tip.layer_depth = kit_ui::element::LayerDepth::Foreground;
    layer.float(floats::INSPECTOR, Some(tip));
    let inward = if inspected.x >= half_width { 1.0 } else { 0.0 };
    let anchor = Anchor::new(
        ElementId(u32::from(inspected.slot.0)),
        Vec2::new(0.5, 0.0),
        Vec2::new(inward, 1.0),
        -Vec2::Y * space::S,
    );
    layer.anchor_float(floats::INSPECTOR, anchor, FloatLook::default());
}

/// The card the pointer is over, which the inspector shows, and what decides where it stands.
#[derive(Clone, Debug, PartialEq)]
pub struct Inspected {
    pub slot: ObjectId,
    /// The face it shows.
    pub face: FaceId,
    /// The middle of the card across the window, in logical points.
    pub x: f32,
    /// The top left of the projected box used when choosing the inspector slot.
    pub origin: Vec2,
    /// The boxes of the cards the open prompt marks, which the player may be about to pick and
    /// which the inspector keeps clear of where it can (the web's `keptClear`).
    pub targets: Vec<Rect>,
    /// A hash of the boxes of the flat layer's controls that the inspector would be drawn over,
    /// such as a pile viewer's close button or a step of the phase bar, which the inspector also
    /// keeps clear of where it can. The boxes themselves are passed to `CardInputs::new`; the
    /// hash says when they changed, so that the inspector is placed again.
    pub controls: u64,
    /// Why the open decision refused the click on it, while the pointer has stayed on it
    /// since (`Client::refuse_click`).
    pub refusal: Option<RefusalView>,
    /// The raised card in the hand fan only needs the permission line.
    pub(super) permission_tip: bool,
}

/// The word at the permanent that holds its controller's opponents to sorcery speed: the web's
/// `TimingRefusal`.
pub(super) fn notice(words: &Words) -> Element {
    let label = words.format(&Msg::hud_remaining_sorcery_speed_only());
    let mut word = row()
        .name(&label)
        .background(color::TIMING_REFUSAL)
        .border((color::STAT_DOWN, 1.0))
        .radius(size::TIMING_REFUSAL_RADIUS)
        .passes(true)
        .child(text(&label).style(type_style::TIMING_REFUSAL));
    let (across, down) = (
        size::TIMING_REFUSAL_PADDING_X,
        size::TIMING_REFUSAL_PADDING_Y,
    );
    word.style.padding = [down, across, down, across];
    word
}

/// The inspector's corner radius, `.inspect`'s `border-radius`.
const RADIUS: f32 = size::INSPECTOR_RADIUS;

/// The card details and geometry used to build the inspector.
pub struct CardInputs<'a> {
    inspected: &'a Inspected,
    object: &'a ObjectView,
    name: &'a str,
    data: Inspector,
    area: Rect,
    card: Card,
    taken: bool,
    log_toggle: Option<Rect>,
    extra_height: f32,
    place: Placed,
    costs: Option<(u64, &'a [PaidCost])>,
    printed: Option<[i32; 2]>,
    refused_by: Option<&'a str>,
    /// The original front face shown beside a transformed permanent, headed "Transformed From".
    transformed_from: Option<(&'a str, FaceId)>,
    words: &'a Words,
}

/// Inputs that affect the inspector's card panel.
#[derive(PartialEq)]
pub struct CardKey {
    inspected: Inspected,
    object: ObjectView,
    data: Inspector,
    area: Rect,
    card: Card,
    place: Placed,
    costs: Option<(u64, Vec<PaidCost>)>,
    printed: Option<[i32; 2]>,
    refused_by: Option<String>,
    transformed_from: Option<FaceId>,
}

impl<'a> CardInputs<'a> {
    #[must_use]
    pub fn new(
        (inspected, controls): (&'a Inspected, &[Rect]),
        profile: Profile,
        view: &'a PlayerView,
        faces: &FaceList,
        words: &'a Words,
    ) -> Option<Self> {
        let object = view
            .objects
            .iter()
            .find(|object| object.slot == inspected.slot)?;
        let name = object.name.as_deref()?;
        let costs = view.stack.iter().find_map(|item| match item {
            StackItem::Spell { slot, x, paid, .. } if *slot == object.slot => {
                Some((*x, paid.as_slice()))
            }
            _ => None,
        });
        let refused_by = match &inspected.refusal {
            Some(RefusalView::Timing { by: Some(by) }) => view
                .objects
                .iter()
                .find(|object| object.slot == *by)
                .and_then(|object| object.name.as_deref()),
            _ => None,
        };
        let transformed_from = (object.zone == ZoneName::Battlefield
            && object.transformed
            && object.facing == Facing::Up)
            .then(|| {
                let other = object.other_face.as_deref()?;
                Some((other, faces.find(other)?))
            })
            .flatten();
        let data = profile.data().table.inspector?;
        let area = profile.slot(SlotName::Inspector)?.rect;
        let card = profile.card();
        let taken = !view.stack.is_empty() || !inspected.targets.is_empty();
        // The log toggle can appear in the same frame as the inspector, before it has a box in
        // the previous frame. Reserve its profile position even on that first frame.
        let log_toggle = match super::super::log::Layout::for_profile(profile, false) {
            Some(super::super::log::Layout::Column { toggle, .. }) => Some(Rect {
                x: toggle.x,
                y: toggle.y,
                width: size::ICON_BUTTON,
                height: size::ICON_BUTTON,
            }),
            _ => None,
        };
        let clear = clear_rects(inspected, controls, log_toggle);
        let place = stage_place_with_extra(
            area,
            (data, card),
            (inspected.x, inspected.origin),
            taken,
            &clear,
            transformed_from.is_some(),
            0.0,
        );
        Some(Self {
            inspected,
            object,
            name,
            data,
            area,
            card,
            taken,
            log_toggle,
            extra_height: 0.0,
            place,
            costs,
            printed: faces.find(name).and_then(|face| faces.get(face)?.printed),
            refused_by,
            transformed_from,
            words,
        })
    }

    pub(super) fn key(&self) -> CardKey {
        CardKey {
            inspected: self.inspected.clone(),
            object: self.object.clone(),
            data: self.data,
            area: self.area,
            card: self.card,
            place: self.place,
            costs: self.costs.map(|(x, paid)| (x, paid.to_vec())),
            printed: self.printed,
            refused_by: self.refused_by.map(str::to_owned),
            transformed_from: self.transformed_from_face(),
        }
    }

    pub(super) fn transformed_from_face(&self) -> Option<FaceId> {
        self.transformed_from.map(|(_, face)| face)
    }

    pub(super) fn corner(&self) -> Vec2 {
        self.inspected.origin + self.place.offset
    }

    pub(super) fn area(&self) -> Rect {
        self.area
    }

    pub(super) fn place(&self) -> Placed {
        self.place
    }

    pub(super) fn overlaps_clear(&self, rect: Rect, controls: &[Rect]) -> bool {
        let hits = |other: &Rect| {
            rect.x < other.x + other.width
                && other.x < rect.x + rect.width
                && rect.y < other.y + other.height
                && other.y < rect.y + rect.height
        };
        self.inspected.targets.iter().any(hits)
            || controls.iter().any(hits)
            || self.log_toggle.as_ref().is_some_and(hits)
    }

    pub(super) fn overflows_area(&self, rect: Rect) -> bool {
        rect.y < self.area.y || rect.y + rect.height > self.area.y + self.area.height
    }

    /// Re-runs placement when the laid-out inspector is taller than the face-only estimate
    /// (because of rules text, progress or state lines) and therefore overlaps a control.
    pub(super) fn replace_for_height(&mut self, actual_height: f32, controls: &[Rect]) -> bool {
        let per_point = self.data.stage_height / self.area.height;
        let pad = self.data.pad / per_point;
        let inner = self.place.panel_width - 2.0 * pad;
        let base =
            inner * (self.card.height / self.card.width) + 2.0 * pad + self.data.artist / per_point;
        let extra = (actual_height - base).max(0.0);
        if extra <= self.extra_height {
            return false;
        }
        self.extra_height = extra;
        let clear = clear_rects(self.inspected, controls, self.log_toggle);
        let next = stage_place_with_extra(
            self.area,
            (self.data, self.card),
            (self.inspected.x, self.inspected.origin),
            self.taken,
            &clear,
            self.transformed_from.is_some(),
            self.extra_height,
        );
        if next == self.place {
            return false;
        }
        self.place = next;
        true
    }
}

fn clear_rects(inspected: &Inspected, controls: &[Rect], log_toggle: Option<Rect>) -> Vec<Rect> {
    let mut clear = Vec::with_capacity(
        inspected.targets.len() + controls.len() + usize::from(log_toggle.is_some()),
    );
    clear.extend_from_slice(&inspected.targets);
    clear.extend_from_slice(controls);
    if let Some(toggle) = log_toggle {
        clear.push(toggle);
    }
    clear
}

fn face_box(face: FaceId, name: &str, inner: f32, card: Card) -> Element {
    Element {
        shows: Some(Shown::Face(face, FaceSize::Full)),
        ..Element::new(Role::Region)
    }
    .name(name)
    .width(inner)
    .height(inner * card.height / card.width)
}

/// The note under a card of the viewer's library that the opponent cannot see
/// (`ObjectView::private`), in Arena's words beside a hovered card of a private look
/// (yvNZVakbnrQ 34:30.5, 19:37.5): a heading over a dim line, as a condition's progress is.
fn private_note(inner: f32, words: &Words) -> Element {
    column()
        .gap(space::S)
        .child(
            text(&words.format(&Msg::hud_inspector_private()))
                .style(type_style::BODY)
                .max_width(inner),
        )
        .child(
            text(&words.format(&Msg::hud_inspector_private_hidden()))
                .style(type_style::BODY)
                .color(color::TEXT_DIM)
                .max_width(inner),
        )
}

/// The lines of `state`, each a text `inner` wide at most. A creature can hold the same granted
/// ability once for each source: when each player controls a permanent that grants it, the
/// creature has it twice, and each line is shown. Siblings must have distinct names, so the nth
/// repeat of a line is named with its number in front; the words on screen stay as they are.
fn state_lines(input: &CardInputs<'_>, inner: f32) -> Vec<Element> {
    let mut seen: Vec<(String, usize)> = Vec::new();
    state(input)
        .into_iter()
        .map(|line| {
            let times = if let Some((_, times)) = seen.iter_mut().find(|(said, _)| *said == line) {
                *times += 1;
                *times
            } else {
                seen.push((line.clone(), 1));
                1
            };
            let mut shown = text(&line)
                .style(type_style::BODY)
                .color(color::TEXT_DIM)
                .max_width(inner);
            if times > 1 {
                shown = shown.name(&(times.to_string() + &line));
            }
            shown
        })
        .collect()
}

/// The full-size face and its current state.
pub(super) fn inspector(input: &CardInputs<'_>) -> Element {
    let (inspected, name, place, data) = (input.inspected, input.name, input.place, input.data);
    let pad = data.pad / (data.stage_height / input.area.height);
    let inner = place.panel_width - 2.0 * pad;
    let face = face_box(inspected.face, "face", inner, input.card);
    let progress = input.object.condition_progress.iter().map(|fact| {
        column()
            .gap(space::S)
            .child(
                text(&fact.heading(&input.words.format(&fact.label)))
                    .style(type_style::BODY)
                    .max_width(inner),
            )
            .children((!fact.description.is_empty()).then(|| {
                text(&input.words.format(&fact.description))
                    .style(type_style::BODY)
                    .color(color::TEXT_DIM)
                    .max_width(inner)
            }))
            .children((!fact.items.is_empty()).then(|| {
                let items: Vec<String> = fact
                    .items
                    .iter()
                    .map(|item| input.words.format(item))
                    .collect();
                text(&items.join(", "))
                    .style(type_style::BODY)
                    .color(color::TEXT_DIM)
                    .max_width(inner)
            }))
    });
    let lines = state_lines(input, inner);
    let panel_name = if input.transformed_from.is_some() {
        name.to_owned()
    } else {
        format!("{name}, inspected")
    };
    let mut panel = column()
        .name(&panel_name)
        .width(place.panel_width)
        .padding(pad)
        .gap(space::S)
        .background(color::SURFACE_SUNK)
        .radius(RADIUS)
        .passes(true)
        .child(face)
        .children(progress)
        .children(
            input
                .object
                .private
                .then(|| private_note(inner, input.words)),
        )
        .children(lines)
        .children(
            inspected
                .refusal
                .as_ref()
                .map(|reason| refusal(reason, input.refused_by, inner, input.words)),
        );
    if let Some((other_name, other_face)) = input.transformed_from {
        // Arena shows the original face beside a transformed permanent under "Transformed From"
        // (Jid9FrYiQSs 12:33.5, AhTcvQ-lQQQ 20:59.0).
        let original = column()
            .name(&format!("Transformed From: {other_name}"))
            .width(place.panel_width)
            .padding(pad)
            .gap(space::S)
            .align_items(Align::Center)
            .background(color::SURFACE_SUNK)
            .radius(RADIUS)
            .passes(true)
            .child(
                text(&input.words.format(&Msg::hud_inspector_transformed_from()))
                    .style(type_style::PILL)
                    .color(color::TEXT)
                    .max_width(inner),
            )
            .child(face_box(other_face, "original face", inner, input.card));
        let (first, second) = if place.on_left {
            (original, panel)
        } else {
            (panel, original)
        };
        let mut pair = row()
            .name(&format!("{name}, inspected"))
            .gap(space::S)
            .align_items(Align::Start)
            .passes(true)
            .child(first)
            .child(second);
        pair.layer_depth = kit_ui::element::LayerDepth::Foreground;
        return pair;
    }
    panel.layer_depth = kit_ui::element::LayerDepth::Foreground;
    panel
}

/// The line under the state that says why a click on the card was refused.
fn refusal(reason: &RefusalView, by: Option<&str>, inner: f32, words: &Words) -> Element {
    let words = words.format(&refusal_words(reason, by));
    let kind = ["Can't play", "Can't attack"][usize::from(reason.is_attack())];
    let mut line = row()
        .name(&format!("{kind}: {words}"))
        .justify_content(kit_ui::element::Justify::Center)
        .max_width(inner)
        .background(color::REFUSAL)
        .radius(size::REFUSAL_RADIUS)
        .child(
            text(&words)
                .style(type_style::REFUSAL)
                .color(color::STAT_DOWN),
        );
    let (x, y) = (size::REFUSAL_PADDING_X, size::REFUSAL_PADDING_Y);
    line.style.padding = [y, x, y, x];
    line
}

/// Why a card can't be played or a creature can't attack.
#[must_use]
pub fn refusal_words(reason: &RefusalView, by: Option<&str>) -> Msg {
    use RefusalView as R;
    match (reason, by) {
        (R::Timing { .. }, Some(by)) => {
            Msg::hud_inspector_refusal_timing_by(by.split(',').next().unwrap_or(by))
        }
        (R::Timing { .. }, None) => Msg::hud_inspector_refusal_timing(),
        (R::LandPlayed, _) => Msg::hud_inspector_refusal_land_played(),
        (R::Mana, _) => Msg::hud_inspector_refusal_mana(),
        (R::Cost, _) => Msg::hud_inspector_refusal_cost(),
        (R::Target, _) => Msg::hud_inspector_refusal_target(),
        (R::Tapped, _) => Msg::hud_inspector_refusal_tapped(),
        (R::SummoningSickness, _) => Msg::hud_inspector_refusal_summoning_sickness(),
        (R::CantAttack, _) => Msg::hud_inspector_refusal_cant_attack(),
        (R::DefenderNeeds { subtype }, _) => {
            Msg::hud_inspector_refusal_defender_needs(subtype.as_str())
        }
    }
}

/// The lines under the face that say what the face cannot, in the web's order: its note, the
/// value it chose, the card a copy really is, that it is phased out, its owner when another
/// player controls it, its power and toughness against the printed ones, its counters, its
/// damage and summoning sickness, and on the stack, its X and the costs it was cast with.
fn state(input: &CardInputs<'_>) -> Vec<String> {
    let object = input.object;
    let words = input.words;
    let mut lines = Vec::new();
    lines.extend(
        object
            .class_level()
            .map(|level| words.format(&Msg::hud_inspector_level(i64::from(level)))),
    );
    lines.extend(object.note.clone());
    lines.extend(
        (object.chosen.as_ref()).map(|c| words.format(&Msg::hud_inspector_chosen(c.as_str()))),
    );
    lines.extend(object.type_line.clone());
    if let Some(rules) = &object.text {
        lines.extend(rules.lines().filter(|l| !l.is_empty()).map(str::to_owned));
    }
    // The abilities other objects granted, which no paragraph of the printed text says.
    lines.extend(object.granted.iter().cloned());
    lines.extend(
        (object.really.as_ref())
            .map(|really| words.format(&Msg::hud_inspector_copy(really.as_str()))),
    );
    if object.zone == ZoneName::Battlefield && object.keywords.contains(&Keyword::Shadow) {
        lines.push(words.format(&Msg::hud_inspector_shadow()));
    }
    lines.extend((object.phased_out).then(|| words.format(&Msg::hud_inspector_phased_out())));
    if object.zone == ZoneName::Exile {
        lines.extend(
            object
                .entered_exile_this_turn
                .then(|| words.format(&Msg::hud_inspector_entered_exile())),
        );
        let eot = object.exile_permission == Some(CastDuration::EndOfTurn);
        lines.extend(eot.then(|| words.format(&Msg::hud_inspector_may_play())));
    }
    if object.zone == ZoneName::Battlefield {
        if object.owner != object.controller {
            let owner = match object.owner {
                vellum_protocol::protocol::Side::YOU => Msg::hud_notices_you(),
                vellum_protocol::protocol::Side::OPPONENT => Msg::hud_notices_opponent(),
                _ => unreachable!("two seats"),
            };
            lines.push(words.format(&Msg::hud_inspector_owner(owner)));
        }
        if let (Some(pt), Some([power, toughness])) = (&object.pt, input.printed)
            && (pt.power, pt.toughness) != (i64::from(power), i64::from(toughness))
        {
            lines.push(words.format(&Msg::hud_inspector_stats(
                i64::from(power),
                i64::from(toughness),
                pt.power,
                pt.toughness,
            )));
        }
    }
    for counter in object.counters.iter().filter(|counter| counter.count != 0) {
        lines.push(counter.kind.count_label(counter.count));
    }
    if object.zone == ZoneName::Battlefield {
        if object.damage > 0 {
            lines.push(words.format(&Msg::hud_inspector_damage(object.damage)));
        }
        if object.summoning_sick {
            lines.push(words.format(&Msg::hud_inspector_summoning_sick()));
        }
    }
    if object.zone == ZoneName::Stack
        && let Some((x, paid)) = input.costs
    {
        if x > 0 {
            lines.push(words.format(&Msg::hud_inspector_x(i64::try_from(x).unwrap_or(i64::MAX))));
        }
        let costs = paid
            .iter()
            .filter(|cost| **cost != PaidCost::Escape)
            .map(|cost| words.format(&paid_word(*cost)))
            .collect::<Vec<_>>()
            .join(", ");
        if !costs.is_empty() {
            lines.push(words.format(&Msg::hud_inspector_cast_with(costs)));
        }
    }
    lines
}

/// The name of an alternative or additional cost, as its keyword is written.
fn paid_word(cost: PaidCost) -> Msg {
    match cost {
        PaidCost::Kicker => Msg::hud_inspector_paid_kicker(),
        PaidCost::Offspring => Msg::hud_inspector_paid_offspring(),
        PaidCost::Impending => Msg::hud_inspector_paid_impending(),
        PaidCost::Overload => Msg::hud_inspector_paid_overload(),
        PaidCost::Evoke => Msg::hud_inspector_paid_evoke(),
        PaidCost::Flashback => Msg::hud_inspector_paid_flashback(),
        PaidCost::Escape => Msg::hud_inspector_paid_escape(),
        PaidCost::Replicate => Msg::hud_inspector_paid_replicate(),
    }
}

/// An inspector slot described relative to its card.
pub use kit_base::data::profiles::InspectorPlace as Placed;

/// `inspectorPlace`, on a stage as tall as `data.stage_height` and as wide as `window`'s shape
/// makes it, turned into logical points of `window`.
#[must_use]
pub fn stage_place(
    area: Rect,
    (data, card): (Inspector, Card),
    card_pos: (f32, Vec2),
    taken: bool,
    targets: &[Rect],
    dual: bool,
) -> Placed {
    stage_place_with_extra(area, (data, card), card_pos, taken, targets, dual, 0.0)
}

/// `stage_place`, accounting for `extra_height` (in logical points) below the card face.
#[must_use]
pub fn stage_place_with_extra(
    area: Rect,
    (data, card): (Inspector, Card),
    card_pos: (f32, Vec2),
    taken: bool,
    targets: &[Rect],
    dual: bool,
    extra_height: f32,
) -> Placed {
    let boxes: Vec<[f32; 4]> = targets
        .iter()
        .map(|target| [target.x, target.y, target.width, target.height])
        .collect();
    data.place_with_extra(
        [area.x, area.y, area.width, area.height],
        card.height / card.width,
        card_pos,
        taken,
        &boxes,
        (dual, extra_height),
    )
}
