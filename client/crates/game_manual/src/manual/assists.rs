//! What the manual table's assists show (docs/manual-multiplayer.md, "Assists"), each of which
//! the table answers through `Answer`, not a table action:
//!
//! - the proposal panel: the changes turn upkeep or combat suggests, each line with a checkbox,
//!   and Apply, which commits the checked lines as one undoable batch (the web's
//!   `ProposalPanel`, `ui/src/table/ProposalPanel.tsx`). The table marks each affected card
//!   itself, with a suggested mark in the view's script. On the desktop the panel stands in the
//!   log's column at the table's left edge. A compact table opens it in a clear lane
//!   at the edge of the battlefield.
//! - state nudges' labels: a small button on each card or life total a nudge is about, which
//!   applies the nudge's action (the web's `CardLabels` and `LifeLabels`,
//!   `ui/src/table/Labels.tsx`);
//! - the sorting tray, the prompt the table holds while a player scries, surveils or looks at
//!   their top cards: the cards not yet placed, then each pile's cards in order. A press on an
//!   unplaced card puts it at the end of the top pile; one on a placed card moves it to the end
//!   of the other pile, or to the front of the only one (`clickCard` in the web's
//!   `TablePromptView`, `ui/src/table/TablePromptView.tsx`). Done is enabled once every card is
//!   placed, and Cancel leaves the cards where they were.

use crate::features::proposals::Message as ProposalsMessage;
use game_hud::hud::anchors::anchor_target;
use game_hud::hud::placement_scene::PlacementScene;
use game_table::words::Words;
use kit_base::data::profiles::SlotName;
use kit_base::{data::Card, geometry::Rect};
use vellum_messages::Msg;
use vellum_protocol::PlayerView;
use vellum_protocol::protocol::{
    Answer, LabelView, ObjectId, PileName, ProposalView, Side, TablePrompt, TargetRef, ZoneName,
};
use vellum_protocol::script::Subject;

use glam::Vec2;

use crate::features::table::Message as TableMessage;
use game_hud::inspect::viewer::object_box;
use game_table::profiles::Profile;
use game_table::table::Window;
use kit_base::tokens::{color, size, space, type_style};
use kit_frame::frame::ElementId;
use kit_ui::element::{Align, Anchor, Element, Overflow, column, row, text};
use kit_ui::input::Size;
use kit_ui::widgets::screen::overlay;
use kit_ui::widgets::start_panel::{checkbox, small};
use kit_ui::widgets::{button, primary};

/// The proposals, with a checkbox per change and Apply for each proposal. Like the web's
/// compact footer, the open review needs its own space so players can still use the cards.
#[must_use]
pub fn proposals(
    proposals: &[ProposalView],
    opened: Option<u32>,
    window: Window,
    profile: Profile<'_>,
    bounds: Option<Rect>,
    metrics: kit_base::data::flat::Manual,
    words: &Words,
) -> Option<Element> {
    let first = proposals.first()?.id;
    let say = |message: Msg| words.format(&message);
    let heading = say(Msg::table_proposals());
    let mut panel = column()
        .name(&heading)
        .gap(space::M)
        .padding(space::M)
        .background(color::PANEL)
        .border((color::METAL, size::BORDER))
        .radius(size::PANEL_RADIUS);
    let Some(slot) = profile.slot(SlotName::ManualProposals) else {
        panel = panel
            .children(proposals.iter().map(|each| proposal(each, None, words)))
            .width(metrics.log.width);
        panel.anchor = Some(Anchor::Point(
            Vec2::new(metrics.edge, window.size.height / 2.0),
            Vec2::new(0.0, 0.5),
        ));
        return Some(panel);
    };
    let rect = slot.rect;
    let target = profile.data().checks.target_points;
    let open = opened == Some(first);
    let hide = say(Msg::table_proposals_hide());
    let name = if open {
        hide.clone()
    } else {
        say(Msg::table_proposals_show())
    };
    let mut toggle = small(button(&heading))
        .min_height(target)
        .name(&name)
        .selected(open)
        .on_press(ProposalsMessage::Toggle((!open).then_some(first)));
    toggle.style.padding = [0.0, space::M, 0.0, space::M];
    toggle.anchor = Some(Anchor::Point(
        Vec2::new(rect.x + rect.width, rect.y),
        Vec2::X,
    ));
    if !open {
        return Some(toggle);
    }

    let body = column()
        .name("proposal changes")
        .gap(space::M)
        .min_height(0.0)
        .overflow(Overflow::ScrollY)
        .children(
            proposals
                .iter()
                .map(|each| proposal(each, Some(target), words)),
        );
    if let Some(bounds) = bounds {
        // The toggle is the panel's first row, since the panel's slot is where the toggle
        // would otherwise stand over its contents.
        panel = panel
            .width(bounds.width)
            .max_height(bounds.height)
            .child(toggle)
            .child(body);
        panel.anchor = Some(Anchor::Point(Vec2::new(bounds.x, bounds.y), Vec2::ZERO));
        return Some(column().name("proposal controls").child(panel));
    }
    // If both sides of the battlefield are occupied, use a dismissible review
    // like the command list. The player can return to the board with one press.
    let safe = kit_scene::Slot::safe_area(window);
    panel = panel
        .holds_focus()
        .width(metrics.log.width.min(rect.width))
        .max_height(safe.height - 2.0 * space::M)
        .child(
            small(button(&hide))
                .name(&name)
                .min_height(target)
                .on_press(ProposalsMessage::Toggle(None)),
        )
        .child(body);
    panel.anchor = Some(Anchor::Point(
        Vec2::new(safe.x + safe.width / 2.0, safe.y + safe.height / 2.0),
        Vec2::splat(0.5),
    ));
    Some(panel)
}

/// Declares the open compact panel's placement relative to both battlefields, the stack
/// and the viewer's hand. No slot means the board needs the separate review panel.
#[must_use]
pub fn proposal_bounds(
    proposals: &[ProposalView],
    labels: &[LabelView],
    opened: Option<u32>,
    profile: Profile<'_>,
    layout: Option<&PlacementScene>,
    words: &Words,
) -> Option<Rect> {
    if opened != Some(proposals.first()?.id) {
        return None;
    }
    let [panel, short] = profile.slots([
        SlotName::ManualProposalsPanel,
        SlotName::ManualProposalsShort,
    ]);
    let target = profile.data().checks.target_points;
    // A label row stands over a card's top edge. Its width is not known here, so each is taken
    // as wide as its text could be at the largest.
    let label_boxes: Vec<Rect> = labels
        .iter()
        .filter_map(|label| {
            let TargetRef::Object { slot } = label.on else {
                return None;
            };
            let card = layout?.bounds(ElementId(u32::from(slot.0)))?;
            // A third of a touch target per character is wider than any text there.
            let characters = words.format(&label.text).chars().count();
            let width = characters as f32 * target / f32::from(3_u8) + space::M + space::M;
            Some(Rect {
                x: card.x + (card.width - width) / 2.0,
                y: card.y - target - space::S,
                width,
                height: 2.0 * target + space::S,
            })
        })
        .collect();
    super::profiles::proposal_slot(
        &label_boxes,
        panel?.rect,
        short.map(|slot| slot.rect.height),
        profile.bands()?,
        layout?,
    )
}

/// One proposal's section, its controls as tall as a touch needs on a `phone`.
fn proposal(proposal: &ProposalView, target: Option<f32>, words: &Words) -> Element {
    let &ProposalView { id, revision, .. } = proposal;
    let lines = proposal.lines.iter().map(|line| {
        let whose = words.format(&match line.whose {
            Side::YOU => Msg::table_yours(),
            Side::OPPONENT => Msg::table_theirs(),
            _ => unreachable!("two seats"),
        });
        let press = ProposalsMessage::Line {
            id,
            line: line.id,
            on: !line.on,
        };
        let mut control = checkbox(
            &words.format(&Msg::table_proposal_line(words.format(&line.text), whose)),
            line.on,
        )
        .on_press(press);
        if target.is_some() {
            control.children[0].style.shrink = 0.0;
            control.children[1].style.min_width = Some(0.0);
            control = control.align_self(Align::Stretch);
        }
        touch(control, target)
    });
    let apply_label = words.format(&Msg::table_proposals_apply());
    let apply = touch(small(primary(&apply_label)), target)
        .name(&apply_label)
        .align_self(Align::Start)
        .enabled(proposal.lines.iter().any(|line| line.on))
        .on_press(ProposalsMessage::Apply { id, revision });
    let title = words.format(&proposal.title);
    column()
        .name(&title)
        .gap(space::S)
        .align_items(Align::Start)
        .child(text(&title).style(type_style::BODY).color(color::TEXT))
        .children(lines)
        .child(apply)
}

/// The labels of state nudges: for each permanent and each life total a nudge is about, a row
/// of small buttons standing over its top edge, which follows the card as it moves. A nudge
/// about a card that is not on the battlefield shows nothing, as the web shows none.
#[must_use]
pub fn labels(
    labels: &[LabelView],
    view: &PlayerView,
    profile: Profile<'_>,
    words: &Words,
) -> Vec<Element> {
    let manual = profile.data().manual;
    let target = manual.map(|_| profile.data().checks.target_points);
    let cards = manual.is_none_or(|manual| manual.card_labels);
    let mut on: Vec<(Subject, String, Vec<&LabelView>)> = Vec::new();
    for label in labels {
        let (subject, name) = match label.on {
            TargetRef::Object { slot } => {
                let battlefield = (view.objects.iter())
                    .any(|object| object.slot == slot && object.zone == ZoneName::Battlefield);
                if !battlefield || !cards {
                    continue;
                }
                (
                    Subject::Object { slot },
                    words.format(&Msg::table_labels_card(slot.0.to_string())),
                )
            }
            TargetRef::Player { player } => {
                let whose = match player {
                    Side::YOU => words.format(&Msg::table_your()),
                    Side::OPPONENT => words.possessive("opponent", '\''),
                    _ => unreachable!("two seats"),
                };
                (
                    Subject::Player { player },
                    words.format(&Msg::table_labels_life(whose)),
                )
            }
            TargetRef::Ability { .. } => continue,
        };
        match on.iter_mut().find(|(each, ..)| *each == subject) {
            Some((.., group)) => group.push(label),
            None => on.push((subject, name, vec![label])),
        }
    }
    on.into_iter()
        .map(|(subject, name, group)| {
            let mut tags = row()
                .name(&name)
                .gap(space::S)
                .children(group.into_iter().map(|label| {
                    let text = words.format(&label.text);
                    touch(small(button(&text)), target)
                        .name(&text)
                        .on_press(TableMessage::Label(label.id))
                }));
            // In the compact layout the label straddles the card's top edge. This leaves
            // room to press both the card and the one above it. Larger cards have room
            // for the label in the middle; on windows shorter than `SHORT_WINDOW_HEIGHT`,
            // cards are too short to leave a target-sized strip above and below a centred
            // button, so the label straddles the top edge there too.
            let short_window_card = matches!(subject, Subject::Object { .. })
                && profile.window().size.height < size::SHORT_WINDOW_HEIGHT;
            tags.anchor = Some(if let Some(manual) = manual {
                Anchor::Above(anchor_target(subject), -manual.label_overlap)
            } else if short_window_card {
                Anchor::Above(anchor_target(subject), -space::S)
            } else {
                Anchor::Object(anchor_target(subject), Vec2::splat(0.5))
            });
            tags
        })
        .collect()
}

/// `element`, at least as tall as a touch needs on a `phone` (the "phone sizes" check).
fn touch(element: Element, target: Option<f32>) -> Element {
    if let Some(target) = target {
        element.min_height(target)
    } else {
        element
    }
}

/// The sorting tray of the table's prompt over a window of `window`'s size, if the prompt is a
/// sort: the cards not yet placed in a row, then a row for each pile with its name, and Done
/// and Cancel.
#[must_use]
pub fn sort_tray(view: &PlayerView, window: Size, shape: Card, words: &Words) -> Option<Element> {
    let Some(TablePrompt::Sort {
        title,
        cards,
        piles,
        placed,
    }) = view.table.as_ref()?.prompt.as_ref()
    else {
        return None;
    };
    let card =
        |slot: ObjectId| object_box(view, slot, shape).on_press(TableMessage::SortCard(slot));
    let unplaced = (cards.iter().copied())
        .filter(|slot| !placed.iter().any(|pile| pile.contains(slot)))
        .map(card);
    let mut body = column()
        .name("sort")
        .gap(space::M)
        .align_items(Align::Center)
        .max_height(super::order::tray_height(window))
        .overflow(kit_ui::element::Overflow::ScrollY)
        .child(super::order::tray_grid(
            "unplaced",
            unplaced.collect(),
            window,
        ));
    for (pile, cards) in piles.iter().zip(placed) {
        let name = words.format(&pile_name(*pile));
        body = body.child(
            column()
                .name(&name)
                .gap(space::S)
                .align_items(Align::Center)
                .child(text(&name).style(type_style::BODY).color(color::TEXT_DIM))
                .child(super::order::tray_grid(
                    "cards",
                    cards.iter().copied().map(card).collect(),
                    window,
                )),
        );
    }
    let ready = placed.iter().map(Vec::len).sum::<usize>() == cards.len();
    let done = primary(&words.format(&Msg::table_done()))
        .name("done")
        .enabled(ready)
        .on_press(TableMessage::SortDone);
    let cancel = button(&words.format(&Msg::table_cancel()))
        .name("close")
        .on_press(TableMessage::SortCancel);
    Some(overlay(
        window,
        (title, None),
        None,
        body,
        vec![done, cancel],
    ))
}

/// The words a sorting tray shows over a pile, as the web's tray labels them.
fn pile_name(pile: PileName) -> Msg {
    match pile {
        PileName::Top => Msg::table_pile_top(),
        PileName::Bottom => Msg::table_pile_bottom(),
        PileName::Graveyard => Msg::table_pile_graveyard(),
    }
}

/// What a press on `card` in the sorting tray of `view` answers (`clickCard` in the web's
/// `TablePromptView`): an unplaced card goes to the end of the top pile; a placed one to the
/// end of the other pile, or to the front of the only one. `None` when the view holds no sort,
/// or the card is not in it.
#[must_use]
pub fn sort_answer(view: &PlayerView, card: ObjectId) -> Option<Answer> {
    let Some(TablePrompt::Sort {
        cards,
        piles,
        placed,
        ..
    }) = view.table.as_ref()?.prompt.as_ref()
    else {
        return None;
    };
    if !cards.contains(&card) {
        return None;
    }
    let place = |row: usize, index: usize| {
        Some(Answer::Place {
            card,
            pile: *piles.get(row)?,
            index,
        })
    };
    match placed.iter().position(|pile| pile.contains(&card)) {
        None => {
            let top = piles.iter().position(|pile| *pile == PileName::Top)?;
            place(top, placed.get(top)?.len())
        }
        Some(row) if piles.len() == 1 => place(row, 0),
        Some(row) => {
            let other = 1 - row.min(1);
            place(other, placed.get(other)?.len())
        }
    }
}
