//! Revealed companions and access to their special action.

use game_table::profiles::Profile;
use glam::Vec2;
use kit_base::data::profiles::{Align as ProfileAlign, SizeClass, SlotName};
use kit_base::tokens::{color, size, space, type_style};
use kit_frame::frame::Role;
use kit_ui::element::{
    Align, Anchor, Element, LayerDepth, Shown, TipPlacement, TipSide, column, holder, row, text,
};
use kit_ui::input::{FaceId, FaceSize};
use kit_ui::widgets::screen::backdrop;
use kit_ui::widgets::{button, hover_tip, icon_button, icons, tip_label};
use vellum_protocol::prompt::Purpose;
use vellum_protocol::protocol::{Candidate, CompanionView, DecisionId, PlayerView, Side, Status};

use super::HudIn;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Message {
    Inspect(Side),
    Close,
    Take { decision: DecisionId, index: u16 },
}

const SIDES: [Side; 2] = [Side::YOU, Side::OPPONENT];

/// Use the played view to keep the line visible until the card finishes its flight.
fn displayed<'a>(input: &HudIn<'a>) -> Option<&'a PlayerView> {
    input.played.or(input.view)
}

/// Full-size faces shown in the companion inspector.
pub fn faces(input: &HudIn<'_>) -> impl Iterator<Item = FaceId> {
    displayed(input)
        .into_iter()
        .flat_map(|view| SIDES.map(|side| view.players.at(side).companion.as_ref()))
        .flatten()
        .filter_map(|companion| input.faces?.find(&companion.name))
}

/// One line per revealed companion, with a hover preview on desktop.
#[must_use]
pub fn furniture(input: &HudIn<'_>) -> Option<Element> {
    let view = displayed(input)?;
    if SIDES
        .iter()
        .all(|&side| view.players.at(side).companion.is_none())
    {
        return None;
    }
    Some(
        holder()
            .name("companions")
            .children(SIDES.into_iter().filter_map(|side| line(input, side))),
    )
}

fn line(input: &HudIn<'_>, side: Side) -> Option<Element> {
    let companion = displayed(input)?.players.at(side).companion.as_ref()?;
    let current = input.view?.players.at(side).companion.as_ref();
    let area = input.profile.companion(side)?;
    let compact = input.profile.size_class() == SizeClass::Compact;
    let name = match side {
        Side::YOU => "Your companion",
        Side::OPPONENT => "Opponent's companion",
        _ => unreachable!("two seats"),
    };
    let slot = match side {
        Side::YOU => SlotName::CompanionYou,
        Side::OPPONENT => SlotName::CompanionOpponent,
        _ => unreachable!("two seats"),
    };
    let align_y = input
        .profile
        .data()
        .slots
        .get(&slot)
        .map_or(ProfileAlign::Start, |spec| spec.align_y);
    let (anchor_y, pivot_y) = match align_y {
        ProfileAlign::Start => (area.y, 0.0),
        ProfileAlign::Center => (area.y + area.height * 0.5, 0.5),
        ProfileAlign::End => (area.y + area.height, 1.0),
    };
    let mut line = row()
        .name(name)
        .width(area.width)
        .min_height(area.height)
        .gap(space::S)
        .align_items(Align::Center)
        .on_press(Message::Inspect(side));
    line.role = Role::Button;
    line.layer_depth = LayerDepth::AboveCards;
    line.anchor = Some(Anchor::Point(
        Vec2::new(area.x, anchor_y),
        Vec2::new(0.0, pivot_y),
    ));
    let can_pay = current.is_some_and(|companion| companion.can_pay);
    let cost = side == Side::YOU || can_pay;
    line = line
        .child(crate::art::companion::paw())
        .child(
            text(&companion.name)
                .max_width(area.width - if cost { size::ICON * 2.0 } else { size::ICON })
                .line_clamp(2)
                .style(type_style::TIP)
                .color(color::TEXT)
                .passes(true),
        )
        .children(cost.then(|| {
            text("{3}")
                .style(type_style::TIP)
                .color(if can_pay {
                    color::TEXT
                } else {
                    color::TEXT_DIM
                })
                .opacity(if can_pay { 1.0 } else { 0.5 })
                .passes(true)
        }));

    if compact || side == Side::YOU {
        return Some(line);
    }
    let face = input.faces.and_then(|faces| faces.find(&companion.name));
    let tip = hover_tip(
        String::new(),
        name,
        input.data.flat.tooltip,
        TipPlacement {
            target: Role::Button,
            side: TipSide::Below,
        },
    );
    let mut preview = inspection(input.profile, companion, face, false).passes(true);
    preview.name = tip.name;
    preview.anchor = tip.anchor;
    Some(holder().children([line, preview]))
}

/// A press opens the card and its available action in a dialog over the table.
#[must_use]
pub fn dialog(input: &HudIn<'_>, side: Option<Side>) -> Option<Element> {
    let side = side?;
    let companion = displayed(input)?.players.at(side).companion.as_ref()?;
    let face = input.faces.and_then(|faces| faces.find(&companion.name));
    let actions = row()
        .gap(space::S)
        .children(take(input, side, companion))
        .child(
            icon_button(icons::CLOSE, "close")
                .min_width(size::ICON_BUTTON)
                .on_press(Message::Close),
        );
    let mut panel = inspection(input.profile, companion, face, true).child(actions);
    let window = input.window.size;
    panel.anchor = Some(Anchor::Point(
        Vec2::new(window.width, window.height) * 0.5,
        Vec2::splat(0.5),
    ));
    let mut overlay = holder()
        .name("Companion inspector")
        .modal()
        .holds_focus()
        .child(backdrop(window).passes(false))
        .child(panel);
    overlay.anchor = Some(Anchor::Point(Vec2::ZERO, Vec2::ZERO));
    Some(overlay)
}

fn take(input: &HudIn<'_>, side: Side, companion: &CompanionView) -> Option<Element> {
    let view = input.view?;
    if !input.prompt.is_some_and(|p| p.is(Purpose::Priority))
        || !view
            .players
            .at(side)
            .companion
            .as_ref()
            .is_some_and(|current| current.can_pay && current.name == companion.name)
        || input.viewing.is_some()
    {
        return None;
    }
    let Status::Deciding { decision } = &view.status else {
        return None;
    };
    if decision.acting_for.unwrap_or(Side::YOU) != side {
        return None;
    }
    let (index, candidate) = decision
        .candidates
        .iter()
        .enumerate()
        .find(|(_, c)| c.option == Candidate::Companion)?;
    let mut take = button(&input.words.format(&candidate.label));
    // A label too long for the button stops shrinking at the profile's least text size and is
    // cut with an ellipsis there.
    take.style.fit_least = input.profile.data().checks.text_points.unwrap_or(0.0);
    Some(take.min_height(size::ICON_BUTTON).on_press(Message::Take {
        decision: decision.id,
        index: u16::try_from(index).ok()?,
    }))
}

fn inspection(
    profile: Profile<'_>,
    companion: &CompanionView,
    face: Option<FaceId>,
    dialog: bool,
) -> Element {
    let available = profile.window().size.width - 2.0 * space::M;
    let wide = dialog && profile.size_class() != SizeClass::Compact;
    let max_width = if wide {
        size::VIEWER_MIN_WIDTH * 2.0
    } else {
        size::VIEWER_MIN_WIDTH
    };
    let width = available.min(max_width);
    let card = width / 2.0 - space::M * 2.0;
    let words = width - card - size::TIP_PADDING_X * 2.0 - space::S;
    let face = face.map(|face| {
        let mut element = Element::new(Role::Region)
            .name(&companion.name)
            .width(card)
            .height(card * profile.card().height / profile.card().width)
            .passes(true);
        element.shows = Some(Shown::Face(face, FaceSize::Full));
        element
    });
    let mut panel = tip_label(String::new())
        .width(width)
        .name("Companion information");
    panel.role = Role::Region;
    panel.text = None;
    panel.style.direction = kit_ui::element::Direction::Column;
    panel.layer_depth = LayerDepth::Foreground;
    panel
        .gap(space::S)
        .child(row().gap(space::S).children(face).child(
            column().width(words).gap(space::S)
                .child(explanation("Public Information", "Both you and your opponent can see the front of this card.", words))
                .child(explanation("Chosen Companion", "This card is your chosen companion. Once per game you may pay {3} any time you could cast a sorcery to put it into your hand.", words)),
        ))
}

/// Arena shows both explanations next to the hovered card (3SEgIYXJgdQ 5:52).
fn explanation(title: &str, body: &str, width: f32) -> Element {
    column()
        .child(text(title).style(type_style::MENU_TITLE))
        .child(
            text(body)
                .width(width)
                .style(type_style::TIP)
                .color(color::TEXT_DIM),
        )
}
