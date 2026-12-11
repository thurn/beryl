//! The prompt bar: what the open prompt asks and its buttons, each as the session sent it
//! (docs/vellum-3d.md, "Elements"). Its words, which buttons it has and whether each can be
//! pressed are the session's.

use kit_base::data::profiles::SlotName;

use glam::Vec2;
use vellum_protocol::prompt::{ButtonId, PromptButton, PromptView, Purpose, ShapeBody};

use super::question::{bar_column, question_title};
use super::{Controls, Message, acting_for, dock_sized, title};
use crate::hud::HudIn;
use crate::hud::phase::{clear_of_shared_piles, phase_box};
use crate::hud::placement_scene::{Group, PlacementScene, inset, rect};
use crate::prompts::number::inline_confirm;
use crate::prompts::{Piles, bar_buttons, covers_table, holds_up};
use game_table::words::Words;
use kit_base::data::profiles::{FloatingPrompt, Piece};
use kit_base::geometry::Rect;
use kit_base::tokens::{shadow, size, type_style};
use kit_scene::NodeQuery;
use kit_text::text::TypeStyle;
use kit_ui::element::{Align, Anchor, Element, LayerDepth, TextAlign, column, holder, row, text};
use kit_ui::widgets::{self, icon_button, icons};

/// How far, in logical points, a stacked control's place may reach into a table card (the
/// interface check's `SLACK` in `kit_probe`).
const PICK_SLACK: f32 = 1.0;

mod modes;
mod narrow;
mod pill;
mod waiting;
pub use waiting::OPPONENTS_TURN;
pub(super) use waiting::waiting;

/// The desktop bar stacks actions above the turn button, with Pass On beside it and
/// its caption below. The prompt's question appears where its shape places it.
/// A viewer controlling the opponent sees "For opponent" before that question
/// ([CR 724.5](https://yawgatog.com/resources/magic-rules/#R7245): "While controlling
/// another player, a player makes all choices and decisions the controlled player is
/// allowed to make or is told to make by the rules or by any objects.").
pub(super) fn bar(prompt: &PromptView, input: &HudIn, controls: Option<Controls>) -> Element {
    // The opening screen writes what an opening hand's actions ask over their cards.
    let opening_writes = prompt.is(Purpose::OpeningHand);
    let chooser_writes = crate::prompts::mode::ways_with_centered_controls(prompt, input);
    let asks = if opening_writes || chooser_writes {
        String::new()
    } else {
        title(prompt, input.words, input.view.is_some_and(acting_for))
    };
    let held_up = holds_up(prompt);
    let question = matches!(prompt.body, ShapeBody::YesNo { .. });
    let slots = PromptSlots::new(input, held_up || covers_table(prompt)).map(|slots| PromptSlots {
        keep_clear: crate::prompts::split::ends_area(prompt, input),
        ..slots
    });
    // Venture choices use the modes chooser, with labels supplied by the session.
    if matches!(
        prompt.purpose,
        Purpose::Modes | Purpose::Room | Purpose::Dungeon
    ) && (slots.is_some() || crate::prompts::modal_selection(prompt).is_some())
    {
        return modes::view(prompt, &asks, slots.as_ref(), input);
    }
    if let Some(slots) = slots {
        let mut bar = floating_bar(prompt, &asks, controls, &slots, held_up, input);
        if question && held_up {
            bar.layer_depth = LayerDepth::AboveCards;
        }
        return bar;
    }
    if held_up
        && matches!(
            prompt.purpose,
            Purpose::Surveil | Purpose::ExileCost | Purpose::ExileOtherCost
        )
    {
        return super::heading::browser(prompt, &asks, input);
    }
    if Piles::of(prompt).is_some_and(Piles::is_reveal_pick) {
        return super::heading::reveal_bar(prompt, &asks, input);
    }
    let inline = inline_confirm(prompt);
    // Arena writes the legend rule's question across the middle of the table over its dark band
    // (`krskVfn2v5Q 27:53.0`), though the permanents it picks lie on the battlefield. In the dock
    // its two lines stood over the hand with nothing behind them.
    if let Some(heading) = input.profile.data().hud.heading.filter(|_| {
        (question && !held_up)
            || prompt.is(Purpose::LegendRule)
            || input
                .view
                .is_some_and(|v| super::heading::picks_in_hand(prompt, v))
    }) {
        return super::heading::bar(prompt, &asks, input, controls, heading);
    }
    let payment_heading = (!asks.is_empty() && matches!(prompt.body, ShapeBody::Pay { .. }))
        .then(|| super::heading::payment(prompt, &asks, input))
        .flatten();
    let fitted_dock = question || prompt.is(Purpose::Discard);
    let title = (!asks.is_empty() && payment_heading.is_none()).then(|| {
        let title_length = input.words.format(&prompt.title).chars().count();
        // A long question takes the compact type in any dock, so that at a large font scale
        // it does not wrap to a height that covers the permanents above the dock.
        if fitted_dock || title_length > super::question::LONG_QUESTION {
            question_title(&asks, title_length)
        } else {
            text(&asks)
                .style(type_style::TITLE)
                .text_align(TextAlign::Center)
        }
    });
    let subtitle = (payment_heading.is_none() && !opening_writes && !chooser_writes)
        .then(|| subtitle(prompt, input.words, type_style::BODY.size))
        .flatten();
    if let Some(candidates) = crate::prompts::candidates::bar_buttons(prompt, input) {
        return super::heading::candidate_dock(&candidates, title, subtitle, controls, input);
    }
    let buttons: Vec<&PromptButton> = bar_buttons(prompt)
        .filter(|button| Some(button.id) != inline.map(|button| button.id))
        .filter(|button| !(chooser_writes && button.id == ButtonId::Decline))
        .collect();
    // Retargeting puts Decline above Submit (`3SEgIYXJgdQ 44:57.5`).
    let forward = buttons
        .iter()
        .copied()
        .find(|b| b.primary && !prompt.is(Purpose::Retarget));
    let pass_on = buttons.iter().copied().find(|b| b.id == ButtonId::PassOn);
    let same = |a: Option<&PromptButton>, b: &PromptButton| a.is_some_and(|a| a.id == b.id);
    // The other buttons stack bottom first, as in the web's reversed `.dock-buttons` column.
    let others: Vec<Element> = (buttons.iter().copied())
        .filter(|b| !same(forward, b) && !same(pass_on, b))
        .rev()
        .map(|b| dock_sized(super::heading::action_button(b, input.words, false)))
        .collect();
    // The stepper for X, replicate or multikicker stands with its question over Cancel.
    let (above, below) = if inline.is_some() {
        (controls, None)
    } else {
        (None, controls)
    };
    let dock = bar_column(input.profile)
        .children(title)
        .children(subtitle)
        .children(payment_heading)
        .children(above.map(|controls| controls.element))
        .children(others)
        .children(below.map(|controls| controls.element))
        .children(forward.map(|forward| super::heading::dock_forward(forward, pass_on, input)));
    if fitted_dock && input.profile.fitted_stage().is_some() {
        return widgets::fit_dock_to_stage(dock, input.profile.fitted_stage());
    }
    super::question::scale_short_dock(dock, input.profile)
}

pub(super) use super::question::subtitle;

/// Place the optional pass button, with its label, at the turn action's left and its caption
/// below.
pub fn turn_action(
    pressed: Element,
    pass_on: Option<(&PromptButton, &str)>,
    caption: &str,
) -> Element {
    let pass_on = pass_on.map(|(button_view, label)| {
        widgets::pass_on(label, size::BUTTON_HEIGHT)
            .enabled(button_view.enabled)
            .on_press(Message::Button(button_view.id))
    });
    widgets::dock_action(pressed, pass_on, caption)
}

/// The prompt bar on the phone layout, as the web interface's `PhonePromptDock` and
/// `PhonePromptOver` (`ui/src/stage/PromptBar.tsx`) compose it from the same buttons:
///
/// - The button the prompt puts forward stands at the right of the viewer's strip, where the
///   turn button is, with the one that passes on beside it. When the viewer's hand holds more
///   cards than one fan has room for, its back row stands in the strip, so the dock rises
///   above the hand's top and leaves each card a strip to press.
/// - Its other buttons, and a number's steps, are stacked over the dock. While the prompt holds
///   cards up and puts no button forward, they stand on the dock's line instead, so that they
///   stay clear of the cards the tray lays out over the viewer's rows (`table::phone::tray`).
/// - Where the raised dock or the stacked buttons would stand over a permanent of the viewer's
///   back row, which they would leave without a square to press, they stand in the middle band
///   instead, if they fit there clear of every card and the phase icon: the dock at the band's
///   right end, and the stacked buttons there, beside the dock, or at the band's left end.
///   The pill is narrowed to the room between them. On a table whose players share their
///   piles, the band starts right of the shared piles' column.
/// - What it asks, `asks`, is a pill on the middle band's line, as Arena writes it across the
///   middle of its table, or at the nearest height clear of every card where one lies on that
///   line. While the prompt holds cards up, or lists what it asks
///   about over the table, the table lies under a shade and the pill stands over the strip,
///   beside the stacked buttons. The pill lets the pointer through, so it never covers a card
///   the prompt picks.
fn floating_bar(
    prompt: &PromptView,
    asks: &str,
    controls: Option<Controls>,
    slots: &PromptSlots,
    held_up: bool,
    input: &HudIn,
) -> Element {
    let candidate_buttons = crate::prompts::candidates::bar_buttons(prompt, input);
    let inline = inline_confirm(prompt);
    let buttons: Vec<&PromptButton> = bar_buttons(prompt)
        .filter(|button| Some(button.id) != inline.map(|button| button.id))
        .collect();
    let forward = buttons
        .iter()
        .copied()
        .find(|b| b.primary || (inline.is_some() && b.id == ButtonId::Cancel));
    let forward_candidate = candidate_buttons
        .as_deref()
        .and_then(|l| l.iter().find(|b| b.primary));
    let pass_on = buttons
        .iter()
        .copied()
        .find(|b| b.id == ButtonId::PassOn && !b.primary);
    let others = (buttons.iter().copied())
        .filter(|b| Some(b.id) != forward.map(|f| f.id) && Some(b.id) != pass_on.map(|p| p.id));
    let other_candidates = candidate_buttons
        .as_deref()
        .into_iter()
        .flatten()
        .filter(|b| !b.primary);
    let (gap, height) = (slots.metrics.gap, slots.dock.height);
    let (mut beside_right, mut beside_left, mut dock_bottom) = (0.0, 0.0, slots.dock_bottom());
    let (stepper_box, cancel) = inline
        .and(forward)
        .zip(controls.as_ref())
        .and_then(|(cancel, controls)| narrow::number_in_dock(slots, cancel, controls))
        .unzip();
    let dock = cancel.or_else(|| {
        place_floating_dock(
            prompt,
            forward,
            forward_candidate,
            pass_on,
            slots,
            &mut beside_right,
            &mut dock_bottom,
        )
    });
    let controls_size = controls.as_ref().map(|controls| controls.size);
    let more = column()
        .name("more")
        .gap(gap)
        .align_items(Align::Stretch)
        .children(controls.map(|controls| controls.element))
        .children(others.clone().map(|button| slots.button(button)))
        .children(
            other_candidates
                .clone()
                .map(|b| slots.sized(super::heading::candidate_button(b, false))),
        );
    let strip_over = if slots.opening {
        dock_bottom - height - gap
    } else if beside_right > 0.0 {
        slots.strip_top() - gap
    } else {
        (dock_bottom - height - gap).min(slots.strip_top())
    };
    let over = if held_up && dock.is_none() {
        dock_bottom
    } else {
        strip_over
    };
    let more = (!more.children.is_empty()).then(|| {
        if let Some((bounds, (width, _))) = stepper_box.zip(controls_size) {
            return narrow::place_number(slots, more, bounds, width);
        }
        let size = others
            .map(|b| (slots.label_width(b), height))
            .chain(other_candidates.map(|b| (slots.button_width(&b.label), height)))
            .chain(controls_size)
            .fold(
                (slots.metrics.button_min_width, -gap),
                |(w, t), (bw, bh)| (w.max(bw), t + bh + gap),
            );
        place_floating_more(
            prompt,
            more,
            size,
            over,
            controls_size.is_none(),
            slots,
            &mut beside_left,
            &mut beside_right,
        )
    });
    let pill = pill::in_bar(asks, prompt, slots, strip_over, (beside_left, beside_right));
    let phase = slots.phase_icon(pill.as_ref().map(|(_, bounds)| *bounds));
    // The pill comes first, so that the buttons are drawn over it where they meet.
    holder()
        .name("prompt")
        .children(pill.map(|(pill, _)| pill))
        .children(more)
        .children(dock)
        .children(phase)
}

/// Whether the prompt bar for `input`'s prompt draws the phase icon in the middle band, in place
/// of the game screen's furniture: while it stands on a table it does not shade, so that it can
/// leave the icon out where its pill needs the icon's room. In a crowded band, the pill beside
/// the icon and the bar's buttons can be too narrow for the longest word of what it asks.
#[must_use]
pub fn draws_phase(input: &HudIn) -> bool {
    !input.browser_hidden
        && input.prompt.is_some_and(|prompt| {
            let held = holds_up(prompt) || covers_table(prompt);
            !held && PromptSlots::new(input, held).is_some_and(|slots| slots.phase_icon.is_some())
        })
}

/// Resolves the slots used by a prompt whose controls can move around the cards.
struct PromptSlots<'a> {
    bar: Rect,
    dock: Rect,
    middle: Rect,
    clearance: Rect,
    asked: Rect,
    metrics: FloatingPrompt,
    /// The least size of text the profile's checks allow, in points, or 0.
    text_points: f32,
    scene: Option<&'a PlacementScene>,
    held: bool,
    opening: bool,
    split_gap: Option<Rect>,
    /// Words the table writes on the shaded table that the pill must stand clear of: the
    /// words for the ends of a pile ordered on the library.
    keep_clear: Option<Rect>,
    phase: (f32, f32),
    /// The phase icon the bar draws in the middle band, with the view whose phase it shows.
    phase_icon: Option<(&'a vellum_protocol::PlayerView, Rect)>,
    font_scale: f32,
    words: &'a Words,
}

impl<'a> PromptSlots<'a> {
    fn new(input: &HudIn<'a>, held: bool) -> Option<Self> {
        let profile = input.profile;
        let metrics = profile.data().hud.floating_prompt?;
        let [bar, dock, middle, clearance, asked, phase] = profile.slots([
            SlotName::PromptBar,
            SlotName::PromptDock,
            SlotName::PromptStacked,
            SlotName::PromptClearance,
            SlotName::PromptAsked,
            SlotName::Phase,
        ]);
        let shared = input.view.is_some_and(|view| view.shared.is_some());
        // The shared piles' column stands at the band's left end, and a pill moved up or down
        // to a height clear of the cards would cover the graveyard or exile pile beside it.
        let bar = clear_of_shared_piles(profile, bar?.rect, shared);
        // A profile that gives the phase icon a slot of its own draws it there instead
        // (`phase::corner`), leaving the whole band to the bar.
        let phase_icon = phase
            .filter(|_| {
                profile.data().hud.table.contains(&Piece::Phase)
                    && profile.slot(SlotName::PhaseIcon).is_none()
            })
            .zip(input.view)
            .map(|(phase, view)| {
                let band = clear_of_shared_piles(profile, phase.rect, shared);
                (view, phase_box(band, shared))
            });
        let phase = phase_icon.map_or((bar.x, bar.x), |(_, bounds)| {
            (bounds.x, bounds.x + bounds.width)
        });
        let opening = input.view.is_some_and(crate::screens::opening::in_opening)
            && !input
                .prompt
                .is_some_and(crate::screens::opening::asked_on_table);
        let mut dock = dock?.rect;
        if opening
            && let (Some(wrapped), Some(room)) = (
                profile.data().hud.opening.wrapped_hand,
                profile.slot(SlotName::Opening),
            )
        {
            dock.y = room.rect.y + room.rect.height - wrapped.dock_bottom - dock.height;
        }
        Some(Self {
            bar,
            dock,
            middle: clear_of_shared_piles(profile, middle?.rect, shared),
            clearance: clearance?.rect,
            asked: asked?.rect,
            metrics,
            text_points: profile.data().checks.text_points.unwrap_or(0.0),
            scene: input.placement_scene,
            held,
            opening,
            split_gap: pill::split_gap(input, bar, metrics.asked_gap),
            keep_clear: None,
            phase,
            phase_icon,
            font_scale: input.font_scale,
            words: input.words,
        })
    }

    /// The phase icon the bar draws in the middle band while the table is not shaded
    /// (`draws_phase`), unless the pill, whose box is `pill`, needed the icon's room.
    fn phase_icon(&self, pill: Option<Rect>) -> Option<Element> {
        let (view, bounds) = self.phase_icon.filter(|_| !self.held)?;
        let covered = pill.is_some_and(|pill| {
            pill.x < bounds.x + bounds.width
                && bounds.x < pill.x + pill.width
                && pill.y < bounds.y + bounds.height
                && bounds.y < pill.y + pill.height
        });
        (!covered).then(|| crate::hud::phase::icon(view, bounds))
    }

    /// Where the middle band's room for a pill or a button starts and ends: beside the phase
    /// icon, which stands at one of the band's ends (`phase_box`), and otherwise at the band's
    /// ends.
    fn middle_room(&self) -> (f32, f32) {
        let (phase_left, phase_right) = self.phase;
        let (start, end) = (self.middle.x, self.middle.x + self.middle.width);
        if phase_right <= phase_left {
            (start, end)
        } else if phase_left + phase_right > start + end {
            (start, end.min(phase_left - self.metrics.gap))
        } else {
            (start.max(phase_right + self.metrics.gap), end)
        }
    }

    fn middle_start(&self) -> f32 {
        self.middle_room().0
    }

    fn middle_end(&self) -> f32 {
        self.middle_room().1
    }

    fn strip_top(&self) -> f32 {
        self.clearance.y + self.clearance.height
    }

    fn dock_bottom(&self) -> f32 {
        let bottom = self.dock.y + self.dock.height;
        if self.opening {
            return bottom;
        }
        self.scene
            .into_iter()
            .flat_map(|scene| scene.group(Group::Hand))
            .map(|card| card.y - self.metrics.gap)
            .fold(bottom, f32::min)
    }

    fn dock(
        &self,
        name: &'static str,
        width: f32,
        narrow: Option<f32>,
        left_middle: Option<Rect>,
    ) -> (Rect, usize) {
        let bottom = self.dock_bottom();
        let height = self.dock.height;
        let strip = rect(
            (self.dock.x + self.dock.width) - width,
            bottom - height,
            width,
            height,
        );
        let raised = bottom < self.dock.y + height;
        let middle = |width| {
            raised
                .then(|| self.middle((self.dock.x + self.dock.width) - width, width, height))
                .flatten()
        };
        if raised && let Some(scene) = self.scene {
            scene.raise_dock(
                name,
                Rect {
                    y: self.dock.y,
                    ..strip
                },
            );
        }
        let (slot, placed) = self.place(
            name,
            if raised {
                "prompt.dock raised above hand"
            } else {
                "prompt.dock"
            },
            strip,
            [
                middle(width),
                narrow.and_then(middle),
                left_middle.filter(|_| raised),
            ],
        );
        (placed, slot)
    }

    /// A box `width` by `height` on the middle band's line, starting at `left` or as far left
    /// of it as keeps the box within the band's room beside the phase icon, if it fits there.
    /// A control may reach a point or two past the band's top and foot, where the table's card
    /// piles do too (`middle_overhang`), but not past its ends, or into the shared piles' column
    /// at its left. The creatures' rows stand against the band's edges, so a control reaching
    /// further would cover part of a creature that the prompt may let the player pick.
    fn middle(&self, left: f32, width: f32, height: f32) -> Option<Rect> {
        let left = left.min(self.middle_end() - width);
        (!self.held
            && height <= self.middle.height + 2.0 * self.metrics.middle_overhang
            && left >= self.middle_start())
        .then(|| {
            rect(
                left,
                self.middle.y + (self.middle.height - height) / 2.0,
                width,
                height,
            )
        })
    }

    /// The places on the middle band's line for stacked controls `width` by `height`, with the
    /// right-hand one starting at `right_at`: each side, centred, then with the box's foot, or
    /// its top, on the band's, which reaches past only one edge of the band and so clears the
    /// creatures' row wherever the cards there leave a gap.
    /// Last, for controls that are only buttons (`buttons_only`) and too wide for every place
    /// before, the same two heights at the right end, narrowed to the room right of the cards
    /// there, then at the left end in the room left of the cards. Buttons wrap their words;
    /// number steps and other controls keep their size.
    fn stacked_middles(
        &self,
        right_at: f32,
        width: f32,
        height: f32,
        least: Option<f32>,
    ) -> [Option<Rect>; 10] {
        let start = self.middle_start();
        let narrowed =
            |up| least.and_then(|least| narrow::right_middle(self, (least, width, height), up));
        [
            self.middle(right_at, width, height),
            self.middle(start, width, height),
            self.middle_shifted(right_at, width, height, true),
            self.middle_shifted(right_at, width, height, false),
            self.middle_shifted(start, width, height, true),
            self.middle_shifted(start, width, height, false),
            narrowed(true),
            narrowed(false),
            least.and_then(|least| narrow::left_middle(self, (least, width, height), true)),
            least.and_then(|least| narrow::left_middle(self, (least, width, height), false)),
        ]
    }

    /// Extend one edge into the play area so a tall stack can use an empty side of a row.
    pub(super) fn middle_shifted(
        &self,
        left: f32,
        width: f32,
        height: f32,
        up: bool,
    ) -> Option<Rect> {
        let left = left.min(self.middle_end() - width);
        let top = if up {
            self.middle.y + self.middle.height - height
        } else {
            self.middle.y
        };
        (!self.held
            && left >= self.middle_start()
            && top >= self.clearance.y
            && top + height <= self.strip_top())
        .then_some(rect(left, top, width, height))
    }

    fn place<const N: usize>(
        &self,
        name: &'static str,
        strip_slot: &'static str,
        strip: Rect,
        middle: [Option<Rect>; N],
    ) -> (usize, Rect) {
        let Some(scene) = self.scene else {
            return (0, strip);
        };
        let of = if self.held {
            Vec::new()
        } else {
            let mut of = table_rows();
            of.push(PlacementScene::phase_query());
            of
        };
        let candidates: Vec<_> = std::iter::once(Some(strip))
            .chain(middle)
            .enumerate()
            .filter_map(|(index, bounds)| Some((index, bounds?)))
            .collect();
        // The first candidate is also the fallback on a crowded board, where the buttons
        // must stay available even when no place can clear the table.
        let boxes = candidates.iter().map(|&(index, bounds)| {
            let slot = if index == 0 {
                strip_slot
            } else {
                "prompt.stacked (middle band)"
            };
            // The interface check "no overlap" lets a control reach `SLACK` into a card the
            // prompt lets the player pick, so a place that reached further, as the profile's
            // `overlap` allows for other cards, would be chosen and then fail that check.
            (slot, inset(bounds, self.metrics.overlap.min(PICK_SLACK)))
        });
        scene
            .place_named(name, of, boxes)
            .map_or((0, strip), |(index, _)| candidates[index])
    }
}

fn table_rows() -> Vec<NodeQuery> {
    vec![
        Group::YourRows.children(),
        Group::TheirRows.children(),
        Group::Stack.children(),
        PlacementScene::viewer_controls_query(),
    ]
}

#[expect(
    clippy::too_many_arguments,
    reason = "places stacked floating bar controls"
)]
fn place_floating_more(
    prompt: &PromptView,
    mut more: Element,
    (width, tall): (f32, f32),
    over: f32,
    buttons_only: bool,
    slots: &PromptSlots,
    beside_left: &mut f32,
    beside_right: &mut f32,
) -> Element {
    let (gap, left, right) = (
        slots.metrics.gap,
        slots.bar.x,
        slots.dock.x + slots.dock.width,
    );
    more.style.height = matches!(prompt.body, ShapeBody::Catalog { .. }).then_some(tall);
    let beside = if *beside_right > 0.0 {
        *beside_right + gap
    } else {
        0.0
    };
    let below_stack =
        inline_confirm(prompt).and_then(|_| narrow::number_below_stack(slots, (width, tall), over));
    // Buttons narrow to a button's least width and wrap their words. A payment stepper narrows
    // its amount button, to as narrow as a step.
    let least = if buttons_only {
        Some(slots.metrics.button_min_width)
    } else {
        narrow::least_stepper_width(&more, width)
    };
    let (slot, mut placed) = below_stack.map_or_else(
        || {
            slots.place(
                "stacked prompt controls",
                "prompt.stacked",
                rect(right - width, over - tall, width, tall),
                slots.stacked_middles(right - beside - width, width, tall, least),
            )
        },
        |bounds| (0, bounds),
    );
    match slot {
        1 | 3 | 4 | 7 | 8 => *beside_right = right - placed.x,
        2 | 5 | 6 | 9 | 10 => *beside_left = placed.x + placed.width - left,
        _ => {}
    }
    placed = narrow::fit(slots, slot, placed, &mut more, (buttons_only, width));
    more.anchor = Some(Anchor::Point(
        Vec2::new(placed.x + placed.width, placed.y + placed.height),
        Vec2::ONE,
    ));
    more
}

fn place_floating_dock(
    prompt: &PromptView,
    forward: Option<&PromptButton>,
    forward_candidate: Option<&crate::prompts::candidates::CandidateButton>,
    pass_on: Option<&PromptButton>,
    slots: &PromptSlots,
    beside_right: &mut f32,
    dock_bottom: &mut f32,
) -> Option<Element> {
    if forward.is_none() && forward_candidate.is_none() && pass_on.is_none() {
        return None;
    }
    let (gap, height, right) = (
        slots.metrics.gap,
        slots.dock.height,
        slots.dock.x + slots.dock.width,
    );
    let mut dock = if let Some(b) = forward_candidate {
        row()
            .name("dock")
            .gap(gap)
            .align_items(Align::Center)
            .child(slots.sized(super::heading::candidate_button(b, true)))
    } else {
        dock(forward, pass_on, slots)
    };
    dock.style.height = matches!(prompt.body, ShapeBody::Catalog { .. }).then_some(height);
    let pass_on_width = pass_on.map_or(0.0, |_| height + gap);
    let width = forward_candidate.map_or(0.0, |b| slots.button_width(&b.label) + gap)
        + forward.map_or(0.0, |b| slots.label_width(b) + gap)
        + pass_on.map_or(0.0, |_| height);
    let (placed, slot) = slots.dock("dock", width, None, None);
    let placed = narrow::fit_dock(slots, slot, placed, &mut dock, pass_on_width);
    if slot != 0 {
        *beside_right = right - placed.x;
    } else {
        *dock_bottom = placed.y + placed.height;
    }
    dock.anchor = Some(Anchor::Point(
        Vec2::new(placed.x + placed.width, placed.y + height / 2.0),
        Vec2::new(1.0, 0.5),
    ));
    Some(dock)
}

/// The dock: the button a prompt puts forward, drawn as the primary button, and the one that
/// passes on beside it.
fn dock(
    forward: Option<&PromptButton>,
    pass_on: Option<&PromptButton>,
    slots: &PromptSlots,
) -> Element {
    row()
        .name("dock")
        .gap(slots.metrics.gap)
        .align_items(Align::Center)
        .children(forward.map(|button| slots.button(button)))
        .children(pass_on.map(|button_view| {
            // The web's pass-on button is not an icon button: its face (`.pass-on-face` in
            // `controls.css`) casts no box shadow.
            icon_button(icons::PASS_ON, &slots.words.format(&button_view.label))
                .box_shadow(Vec::new())
                .drop_shadow(shadow::PASS_ON.to_vec())
                .enabled(button_view.enabled)
                .on_press(Message::Button(button_view.id))
        }))
}

impl PromptSlots<'_> {
    /// Estimates how much room a button needs when finding a clear spot for it.
    fn button_width(&self, label: &str) -> f32 {
        (self
            .metrics
            .text_width(label, self.metrics.button_text * self.font_scale)
            + 2.0 * self.metrics.button_padding)
            .max(self.metrics.button_min_width)
    }

    /// Estimates how much room `button_view` needs, by its label.
    fn label_width(&self, button_view: &PromptButton) -> f32 {
        self.button_width(&self.words.format(&button_view.label))
    }

    /// Estimates how wide the longest word of `asks` is in the pill, which a line must hold.
    fn word_width(&self, asks: &str) -> f32 {
        asks.split_whitespace()
            .map(|word| {
                self.metrics
                    .text_width(word, self.metrics.pill_text * self.font_scale)
            })
            .fold(0.0, f32::max)
    }

    /// Estimates how wide the pill must be to say `asks` on one line.
    fn pill_width(&self, asks: &str) -> f32 {
        self.metrics
            .text_width(asks, self.metrics.pill_text * self.font_scale)
            + 2.0 * self.metrics.pill_padding
    }

    fn button(&self, button_view: &PromptButton) -> Element {
        self.sized(super::heading::action_button(
            button_view,
            self.words,
            false,
        ))
    }

    fn sized(&self, element: Element) -> Element {
        let mut element = element
            .height(self.dock.height)
            .min_width(self.metrics.button_min_width)
            .style(TypeStyle {
                size: self.metrics.button_text,
                ..type_style::BUTTON
            });
        let padding = self.metrics.button_padding;
        element.style.padding = [0.0, padding, 0.0, padding];
        element
    }
}
