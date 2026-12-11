//! The opening hand and the mulligan, shown on the game screen before the first turn: the web
//! interface's `Opening` (`ui/src/screens/Opening.tsx`) with the rules of `.opening` in
//! `ui/src/screens/styles/opening.css`. A dimmed table, whether the viewer is on the play, a
//! title, the viewer's hand fanned across the desktop or in rows on the phone, and, while putting
//! cards on the bottom of the library, a row of slots under it. The open prompt's buttons stand in
//! the prompt bar, which `screens::game` adds after this so that the backdrop is drawn under
//! them. The life orbs and the step stops stand under the backdrop, which dims them, as the
//! web's overlay is drawn over its `Hud`.
//!
//! The cards are the hand's scene objects (`Show`): the table moves each from the hand
//! into its box and back (`table::shown`), so no card is drawn at the hand while the opening is
//! shown. A put-on-bottom pick clicks the cards in the row (`Click::On`); the session marks each
//! one picked as selected, and the row shows it in a slot.
//!
//! The opening coin spins before it lands beside the play-or-draw label. In-game coin flips
//! use the separate `announce` notice.
//!
//! When the opponent won the flip, the opening shows the flip for 1.5 seconds however soon
//! they chose, as the web's coin spins (`HudIn::spinning`): the title says who won, the hand
//! is dealt out of sight and no button is offered. Until a button is offered, three gold dots
//! under the title say that the game is waiting, as the web's `.opening-waiting` does.
//!
//! Play or draw, asked before anyone has started, shows its buttons side by side under the title
//! (`choice`, the web's `.opening-choice`), and the game screen leaves the prompt bar out then
//! (`choosing_start`). The other opening buttons stand in the prompt bar.
//!
//! A mulligan moves the hand as Arena's does (`kQSea5k5YQs 27:40.6`, `f3lG55afpgI 9:32.6`,
//! `0VsYGs88NXA 54:16.15`): the old hand drops out of the screen's foot as soon as the newest
//! view says the viewer took one (`leaving`), and the new hand rises from there into its fan
//! (`redealt`). The cards keep their boxes' layout while the old hand drops, so the title and
//! the coin stay where they were. The opponent's mulligan shows only in the line under the
//! title, as Arena's opening covers their side of the table.
//!
//! Not built yet: the web's face-down hand while the viewer has declared a mulligan.

pub mod coin;
mod sizes;

use sizes::{Fan, Sizes};

use glam::Vec2;
use vellum_messages::Msg;
use vellum_protocol::PlayerView;
use vellum_protocol::prompt::{PromptButton, PromptView, Purpose};
use vellum_protocol::protocol::{CardHandling, Declaration, ObjectId, Side, Status, ZoneName};
use vellum_protocol::script::{Mark, Subject};

use crate::hud::HudIn;
use game_table::profiles::Profile;
use game_table::words::Words;
use kit_base::data::Card;
use kit_base::data::hud::OpeningStyle;
use kit_base::paint::Shadow;
use kit_base::tokens::{color, gradient, shadow, size, type_style};
use kit_frame::frame::{ElementId, Role};
use kit_scene::{Show, grid::grid_element};
use kit_space::arrange::Grid;
use kit_text::text::TypeStyle;
use kit_ui::element::{
    Action, Align, Anchor, Element, Justify, Overflow, TextAlign, column, row, text,
};
use kit_ui::widgets::screen::backdrop;
use kit_ui::widgets::{button, primary};

/// The source of the opening overlay, for the client map.
pub const SOURCE: &str = file!();

/// The name of the element that holds the whole opening, its backdrop and its group, which
/// "every step shown" looks for (`game_probe::agent::steps::sample`).
pub const SCREEN_NAME: &str = "opening screen";

/// The starting hand size ([CR 103.5]): "Each player draws a number of cards equal to their
/// starting hand size, which is normally seven."
///
/// [CR 103.5]: https://yawgatog.com/resources/magic-rules/#R1035
const STARTING_HAND: usize = 7;

/// The title, `.opening-title`: 56 points of the serif face, bold.
const TITLE: TypeStyle = type_style::OPENING_TITLE;

/// The line under the title that says what the opponent declared, as Arena's opening says
/// "Your opponent has taken 1 mulligan and may take another after you have made your choice."
const NOTE: TypeStyle = type_style::OVERLAY_INSTRUCTION;

/// Whether the viewer is on the play, `.opening-coin`: 22 points of the serif face.
const COIN: TypeStyle = type_style::OPENING_COIN;

/// Whether the game is in its opening, as the web's `GameScreen` decides it
/// (`ui/src/screens/Game.tsx`): before the first turn, while the game is being decided or
/// played rather than free, over or stopped.
pub fn in_opening(view: &PlayerView) -> bool {
    view.turn.number == 0
        && !matches!(
            view.status,
            Status::Free | Status::Over { .. } | Status::Stopped
        )
}

/// The view the opening shows: the latest whose script has played out, while it is in the
/// opening. The web's `Opening` is drawn from that view, so that its title and hand change only
/// as the table finishes playing the deal, a mulligan or the new hand, never ahead of it.
fn opening_view<'a>(input: &HudIn<'a>) -> Option<&'a PlayerView> {
    input.played.filter(|view| in_opening(view))
}

/// Whether the opening shows the open prompt's buttons itself, side by side under the title,
/// instead of the prompt bar: play or draw, asked before anyone has started, on the desktop
/// layout (`choosingStart` in `ui/src/screens/Opening.tsx`). While it does, the game screen
/// leaves the prompt out.
#[must_use]
pub(crate) fn choosing_start(input: &HudIn) -> bool {
    input.profile.data().hud.opening.start_choice
        && !input.spinning
        && opening_view(input).is_some_and(|view| {
            view.turn.starting.is_none()
                && input.view.is_some_and(|latest| std::ptr::eq(latest, view))
        })
        && input
            .prompt
            .is_some_and(|prompt| !prompt.buttons.is_empty())
}

/// Whether the game screen shows the opening: in the opening, unless the open prompt is a
/// question the table asks, such as the card Gemstone Caverns exiles from the hand it began
/// the game from, which Arena asks over the table with the hand at its foot ("(Gemstone
/// Caverns) Exile a card.", `Jid9FrYiQSs 23:28.0`).
///
/// The opening is also over once the newest view has left it, even while the table still
/// shows an opening view because the scripts after the kept hand wait to play. Otherwise the
/// opening, and the desktop hand that waits below the window under it, came back for a frame
/// whenever the newest view's prompt was withdrawn, as it is while a click awaits the
/// session's reply, and the hand then slid up again from below the window.
#[must_use]
pub fn shown(input: &HudIn) -> bool {
    opening_view(input).is_some()
        && input.view.is_none_or(in_opening)
        && !input.prompt.is_some_and(asked_on_table)
}

/// Whether `prompt`, open in the opening, is asked over the table rather than on the opening
/// screen: every question but who plays first, a mulligan, the cards it puts on the bottom, a
/// companion and the actions of an opening hand.
#[must_use]
pub fn asked_on_table(prompt: &PromptView) -> bool {
    ![
        Purpose::PlayOrDraw,
        Purpose::Mulligan,
        Purpose::PutOnBottom,
        Purpose::Companion,
        Purpose::OpeningHand,
    ]
    .into_iter()
    .any(|purpose| prompt.is(purpose))
}

/// What the game screen shows in the opening, or none once it is over.
#[must_use]
pub fn opening(input: &HudIn) -> Option<Element> {
    if !shown(input) {
        return None;
    }
    let view = opening_view(input)?;
    let you = view.players.you();
    // While the coin spins, the opening does not show who starts, as the web's `Opening` holds
    // it back; the client offers no decision meanwhile.
    let starting = view.turn.starting.filter(|_| !input.spinning);
    // The open prompt belongs to the latest view, so while scripts before it still play the
    // opening offers no decision, as the web's offers none until its view has played out.
    let caught_up = input.view.is_some_and(|latest| std::ptr::eq(latest, view));
    let prompt = input.prompt.filter(|_| caught_up);
    if let Some(actions) = prompt.filter(|prompt| prompt.is(Purpose::OpeningHand)) {
        return Some(opening_actions(input, view, actions));
    }
    let picking = bottom_prompt(prompt);
    let hand: Vec<ObjectId> = (view.objects.iter())
        .filter(|object| object.zone == ZoneName::Hand && object.owner == Side::YOU)
        .map(|object| object.slot)
        .collect();
    let picked = |slot: ObjectId| picking.is_some_and(|prompt| selected(prompt, slot));
    let bottom: Vec<ObjectId> = hand.iter().copied().filter(|&slot| picked(slot)).collect();
    // One card per mulligan goes on the bottom, as the web's `toBottom` counts them.
    let to_bottom = if picking.is_some() {
        hand.len()
            .saturating_sub(STARTING_HAND - usize::from(you.mulligans))
            .max(1)
    } else {
        0
    };
    let title = title(view, starting, picking.is_some(), input.words);
    let actions = if picking.is_some() {
        1
    } else {
        prompt.map_or(0, |prompt| crate::prompts::bar_buttons(prompt).count())
    };
    let shown: Vec<ObjectId> = (hand.iter().copied())
        .filter(|&slot| !picked(slot))
        .collect();
    let leaving = leaving(input, view);
    // The opponent choosing who starts shows on the coin, and the opponent considering their
    // hand on their side of the table, so neither shows the dots (`Opening`'s
    // `choosingFirst` and `considering`).
    let choosing_first = opponent_choosing(view, input.spinning);
    let considering = matches!(view.handling, Some(CardHandling::Hand { .. }));
    let choice: Vec<(&PromptButton, String)> = (prompt.filter(|_| choosing_start(input)))
        .into_iter()
        .flat_map(|prompt| &prompt.buttons)
        .map(|button| (button, input.words.format(&button.label)))
        .collect();
    let note = note(view, input.words);
    // The indicator shows once both the view the table shows and the newest view say the
    // opponent is thinking, as `hud::banner` decides.
    let thinking = matches!(view.status, Status::Thinking)
        && input
            .view
            .is_some_and(|latest| matches!(latest.status, Status::Thinking));
    Some(present(
        &Presentation {
            view,
            starting,
            coin: Some(starting == Some(Side::YOU) || choosing_first),
            title: &title,
            note: note.as_deref(),
            hand: &shown,
            hand_shown: if starting.is_none() {
                HandShown::Hidden
            } else if leaving {
                HandShown::Leaving
            } else {
                HandShown::Standing
            },
            rows: hand.len(),
            bottom: &bottom,
            slots: to_bottom.max(bottom.len()),
            actions,
            waiting: actions == 0 && !choosing_first && !considering,
            press: None,
            choice: &choice,
            thinking,
        },
        input.profile,
        input.data.hud.opening,
    ))
}

/// Arena's "Opening Hand Actions" (`FHDdnadkX70 4:51.5`, `Jid9FrYiQSs 23:25.0`): its title and
/// the line under it, and only the cards of the hand that can act, each picked as the prompt
/// opens, over the dimmed table with no coin. A click on a card unpicks or picks it again
/// (the table's card takes the click, as in a put-on-bottom pick), and Submit in the prompt
/// bar takes the actions still picked.
fn opening_actions(input: &HudIn, view: &PlayerView, prompt: &PromptView) -> Element {
    let marked =
        |slot: ObjectId| (prompt.marks.iter()).any(|marked| marked.on == Subject::Object { slot });
    let offered: Vec<ObjectId> = (view.objects.iter())
        .filter(|object| object.zone == ZoneName::Hand && object.owner == Side::YOU)
        .map(|object| object.slot)
        .filter(|&slot| marked(slot))
        .collect();
    let title = input.words.format(&prompt.title);
    let subtitle = input.words.format(&prompt.subtitle);
    let actions = crate::prompts::bar_buttons(prompt).count();
    present(
        &Presentation {
            view,
            starting: None,
            coin: None,
            title: &title,
            note: Some(&subtitle)
                .filter(|line| !line.is_empty())
                .map(String::as_str),
            hand: &offered,
            hand_shown: HandShown::Standing,
            rows: offered.len(),
            bottom: &[],
            slots: 0,
            actions,
            waiting: false,
            press: None,
            choice: &[],
            thinking: false,
        },
        input.profile,
        input.data.hud.opening,
    )
}

/// Whether the viewer's hand that the opening shows is going back to the library: the newest
/// view, still in the opening, counts a mulligan more for the viewer than the view the opening
/// shows, whose script has not played out yet. Arena drops the hand out of the screen's foot
/// within a tenth of a second of the click (`kQSea5k5YQs 27:40.6`), rather than holding it until
/// the new hand is dealt.
fn leaving(input: &HudIn, view: &PlayerView) -> bool {
    input.view.is_some_and(|latest| {
        in_opening(latest) && latest.players.you().mulligans > view.players.you().mulligans
    })
}

/// Whether the viewer's hand that the opening shows is on its way back to the library after a
/// mulligan (`leaving`).
#[must_use]
pub fn mulliganing(input: &HudIn) -> bool {
    shown(input) && opening_view(input).is_some_and(|view| leaving(input, view))
}

/// Whether the hand the opening shows was dealt after a mulligan, so that a card that comes to
/// it rises into its place from the screen's foot, as Arena's new hand does after the old one
/// has dropped (`kQSea5k5YQs 27:40.83`, `f3lG55afpgI 9:33.15`), rather than standing there at
/// once as the first hand does.
#[must_use]
pub fn redealt(input: &HudIn) -> bool {
    shown(input) && opening_view(input).is_some_and(|view| view.players.you().mulligans > 0)
}

/// Whether the coin rocks between the seats while the opponent chooses who starts.
#[must_use]
pub fn opponent_choosing(view: &PlayerView, spinning: bool) -> bool {
    view.turn.starting.is_none() && view.turn.flip_winner == Some(Side::OPPONENT) && !spinning
}

/// Putting a mulligan card on the bottom uses the opening hand's slots.
fn bottom_prompt(prompt: Option<&PromptView>) -> Option<&PromptView> {
    prompt.filter(|prompt| prompt.is(Purpose::PutOnBottom))
}

/// What an opening shows: whether the viewer is on the play (none while that is still being
/// chosen), the title, the cards still in the hand row and those on their way to the bottom,
/// how many cards the hand holds in all (which sizes the phone's rows), how many slots the
/// bottom row has, how many buttons the dock holds, and what a press on a card does, if
/// anything. The engine's game and the manual table each fill it from their own prompt.
///
/// `hand_shown` says how the hand row's cards are drawn (`HandShown`). `waiting` shows the dots
/// under the title.
pub struct Presentation<'a> {
    pub view: &'a PlayerView,
    pub starting: Option<Side>,
    /// Whether to draw the coin and whether it bears the starting player's 1.
    pub coin: Option<bool>,
    pub title: &'a str,
    /// The line under the title, such as what the opponent declared ([`note`]).
    pub note: Option<&'a str>,
    pub hand: &'a [ObjectId],
    pub hand_shown: HandShown,
    pub rows: usize,
    pub bottom: &'a [ObjectId],
    pub slots: usize,
    pub actions: usize,
    pub waiting: bool,
    pub press: Option<fn(ObjectId) -> Action>,
    /// The buttons shown side by side under the title (`.opening-choice`), each with its
    /// label: the first is primary and stands rightmost, as in Arena.
    pub choice: &'a [(&'a PromptButton, String)],
    /// Whether the opponent-thinking indicator shows under the opponent's life orb, where the
    /// heading would stand over it, so the heading stands lower by `thinking_clearance`.
    pub thinking: bool,
}

/// How an opening draws the cards of its hand row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HandShown {
    /// Each card stands in its box.
    Standing,
    /// The row is laid out but none of its cards is drawn, as the web keeps the hand under the
    /// table until it knows who starts, so that the cards are dealt out of sight and then stand
    /// in their places at once.
    Hidden,
    /// The hand is on its way back to the library after a mulligan: its cards keep their places
    /// in the layout but have no boxes, so the table draws each where its script takes it.
    Leaving,
}

/// The opening `shown` describes, over the dimmed table: the coin, the title, the hand and the
/// bottom slots, as the web's `OpeningPresentation` lays them out.
pub fn present(shown: &Presentation, profile: Profile, style: OpeningStyle) -> Element {
    let window = profile.window();
    let Presentation {
        view,
        starting,
        slots,
        ..
    } = *shown;
    let sizes = Sizes::for_profile(shown, profile);
    let card = |slot: ObjectId, width: f32| {
        let mut card = card_box(view, slot, (width, profile.card()));
        card.press = shown.press.map(|press| press(slot));
        card
    };
    let mut coin_row = if shown.coin.is_some() && sizes.fan.is_none() {
        column()
    } else {
        row()
    }
    .name("coin")
    .min_height(sizes.coin_height)
    .align_items(Align::Center);
    let clearance = if shown.thinking {
        style.thinking_clearance * sizes.header_scale.unwrap_or(1.0)
    } else {
        0.0
    };
    coin_row.style.margin = [0.0, 0.0, sizes.coin_gap + clearance, 0.0];
    if let Some(first) = shown.coin {
        coin_row = coin_row
            .gap(sizes.coin_label_gap)
            .child(coin::disc(coin::diameter(profile), first));
    }
    if let Some(starting) = starting {
        let words = if starting == Side::YOU {
            "On the play"
        } else {
            "On the draw"
        };
        let mut label = text(words)
            .style(sizes.coin)
            .color(color::GOLD)
            .passes(true);
        if let Some(scale) = sizes.header_scale {
            label = label.drop_shadow(scaled_shadows(&shadow::OPENING_COIN_LABEL, scale));
        }
        if shown.coin.is_none() {
            label = label.align_self(sizes.coin_align);
        }
        coin_row = coin_row.child(label);
    }
    let mut heading = text(shown.title)
        .style(sizes.title)
        .color(color::TEXT)
        .passes(true);
    if let Some(scale) = sizes.header_scale {
        heading = heading
            .color(color::OPENING_TITLE)
            .drop_shadow(scaled_shadows(&shadow::OPENING_TITLE, scale));
    }
    let note = note_line(shown.note, &sizes);
    let title_gap = if note.is_some() { 0.0 } else { sizes.title_gap };
    heading.style.margin = [0.0, 0.0, title_gap, 0.0];
    let hand_row = hand_grid(shown, &sizes, profile.card(), card);
    let dots = (shown.waiting && profile.data().hud.opening.waiting_dots).then(|| waiting(style));
    let slots_row = (slots > 0).then(|| {
        let boxes = (0..slots).map(|at| match shown.bottom.get(at) {
            Some(&slot) => card(slot, sizes.slot),
            None => empty_slot(at, (sizes.slot, profile.card())),
        });
        let mut slots_row = row()
            .name("Bottom of your library")
            .gap(sizes.slot_gap)
            .children(boxes);
        slots_row.style.margin = [sizes.slots_gap, 0.0, 0.0, 0.0];
        slots_row
    });
    // The pointer goes through to the table's cards, unless the cards here take presses of
    // their own, which they would inherit the passing from.
    let passes = shown.press.is_none() && shown.choice.is_empty();
    let mut screen = column()
        .name("opening")
        .passes(passes)
        .align_items(Align::Center)
        .child(coin_row)
        .child(heading)
        .children(note)
        .child(hand_row)
        .children(slots_row)
        .children(dots)
        .children(choice(shown.choice, style));
    // The flat layer's root puts a screen in its bottom right corner, so the group is anchored
    // below the window's top middle instead, as the web pads `.opening` down from the top.
    let top = Vec2::new(window.size.width / 2.0, sizes.top);
    screen.anchor = Some(Anchor::Point(top, Vec2::new(0.5, 0.0)));
    row()
        .name(SCREEN_NAME)
        .passes(passes)
        // The opening's backdrop is a gradient that leaves the opponent's side of the table
        // clear, in place of the backdrop's flat color.
        .child(
            backdrop(window.size)
                .background([0; 4])
                .background_image(vec![gradient::OPENING_BACKDROP]),
        )
        .child(screen)
}

/// The line under the title, such as the opponent's declaration ([`note`]), which takes the
/// gap under the title in its place.
fn note_line(words: Option<&str>, sizes: &Sizes) -> Option<Element> {
    words.map(|words| {
        let mut line = text(words)
            .style(sizes.note)
            .color(color::TEXT)
            .text_align(TextAlign::Center)
            .max_width(sizes.note_width)
            .passes(true);
        line.style.margin = [0.0, 0.0, sizes.title_gap, 0.0];
        line
    })
}

/// Converts a desktop opening shadow's stage lengths to window points.
fn scaled_shadows(shadows: &[Shadow], scale: f32) -> Vec<Shadow> {
    shadows
        .iter()
        .map(|shadow| Shadow {
            x: shadow.x * scale,
            y: shadow.y * scale,
            blur: shadow.blur * scale,
            spread: shadow.spread * scale,
            ..*shadow
        })
        .collect()
}

/// Shows the hand's scene objects in the opening grid, keeping their boxes while
/// the coin hides the cards.
fn hand_grid(
    shown: &Presentation,
    sizes: &Sizes,
    shape: Card,
    card: impl Fn(ObjectId, f32) -> Element,
) -> Element {
    let item = Vec2::new(sizes.card, sizes.card * shape.height / shape.width);
    let mut hand: Vec<_> = shown
        .hand
        .iter()
        .map(|&slot| card(slot, sizes.card))
        .collect();
    if shown.hand_shown == HandShown::Leaving {
        for card in &mut hand {
            card.show = None;
        }
    }
    if let Some(fan) = sizes.fan.filter(|_| shown.hand_shown != HandShown::Hidden) {
        fan_hand(&mut hand, item.y, fan);
    }
    let columns = sizes.hand_columns.unwrap_or(hand.len());
    let grid = Grid::new(columns, item, Vec2::splat(sizes.card_gap));
    let width = grid.size(sizes.hand_columns.unwrap_or(hand.len())).x;
    let mut hand_row = grid_element(row().name("hand"), hand, grid, width, true);
    if let Some(height) = sizes.hand_height {
        hand_row = hand_row.max_height(height).overflow(Overflow::ScrollY);
    }
    if shown.hand_shown == HandShown::Hidden {
        // The cards' boxes lie outside this empty strip's clip, so the table draws none of
        // them through their Show relations, and the strip takes no room, as the web's empty
        // `.opening-hand` takes none.
        hand_row = row()
            .name("hand held")
            .height(0.0)
            .overflow(Overflow::Clip)
            .passes(true)
            .child(hand_row);
    }
    hand_row
}

/// Adds the web's `.opening-fan` transform without changing the grid's layout.
#[expect(
    clippy::cast_precision_loss,
    reason = "an opening hand holds only a few cards"
)]
fn fan_hand(cards: &mut [Element], height: f32, fan: Fan) {
    let middle = (cards.len() as f32 - 1.0) / 2.0;
    let from_pivot = Vec2::new(0.0, -height / 2.0);
    for (index, card) in cards.iter_mut().enumerate() {
        let offset = index as f32 - middle;
        let turn = offset * fan.turn;
        // The web rotates around the bottom center. Move the box's center by the same
        // rotation about that pivot, then apply the web's vertical offset.
        card.style.translation = Vec2::from_angle(turn).rotate(from_pivot) - from_pivot
            + Vec2::new(0.0, offset * offset * fan.drop);
        card.show = card.show.map(|show| show.with_turn(turn));
    }
}

/// The play or draw buttons, `.opening-choice`: a row reversed so that the first button stands
/// on the right, 40 points apart (so the children are laid out last to first), each at least
/// `--button-width` wide, 40 points under what precedes them.
fn choice(buttons: &[(&PromptButton, String)], metrics: OpeningStyle) -> Option<Element> {
    if buttons.is_empty() {
        return None;
    }
    let mut choice = row()
        .name("choice")
        .gap(metrics.choice_gap)
        .justify_content(Justify::Center);
    choice.style.margin = [metrics.choice_top, 0.0, 0.0, 0.0];
    Some(
        choice.children(buttons.iter().enumerate().rev().map(|(at, (view, label))| {
            let widget = if at == 0 { primary } else { button };
            widget(label)
                .min_width(size::BUTTON_WIDTH)
                .enabled(view.enabled)
                .on_press(crate::prompts::bar::Message::Button(view.id))
        })),
    )
}

/// The three gold dots under the title while the game waits for the session or the opponent,
/// `.opening-buttons` holding `.working-dots.opening-waiting`: 34-point type whose dots are
/// 0.26em wide, 0.22em apart, 0.3em in from the row's start. The web pulses them; these stand
/// still.
fn waiting(metrics: OpeningStyle) -> Element {
    let dot = |at: usize| {
        row()
            .name(&format!("dot {}", at + 1))
            .width(metrics.dot)
            .height(metrics.dot)
            .radius(metrics.dot / 2.0)
            .background(color::GOLD)
            .passes(true)
    };
    let mut dots = row()
        .name("working")
        .gap(metrics.dot_gap)
        .passes(true)
        .children((0..3).map(dot));
    dots.style.margin = [0.0, 0.0, 0.0, metrics.dot_inset];
    let mut buttons = row()
        .name("waiting")
        .min_height(metrics.waiting_height)
        .align_items(Align::Center)
        .passes(true)
        .child(dots);
    buttons.style.margin = [metrics.waiting_gap, 0.0, 0.0, 0.0];
    buttons
}

/// The title, as the web's `Opening` words it, given who starts as the opening shows it.
fn title(view: &PlayerView, starting: Option<Side>, picking: bool, words: &Words) -> String {
    let you = view.players.you();
    let message = match starting {
        None if view.turn.flip_winner == Some(Side::YOU) => Msg::hud_opening_you_won_flip(),
        None => Msg::hud_opening_opponent_won_flip(),
        Some(_) if picking => Msg::hud_opening_put_on_bottom(),
        Some(_) if you.mulligan == Declaration::WillFreeMulligan => {
            Msg::hud_opening_free_mulligan()
        }
        Some(_) if you.mulligan == Declaration::WillMulligan => Msg::hud_opening_mulligan(),
        Some(_) if you.mulligans == 0 => Msg::hud_opening_hand(),
        Some(_) => Msg::hud_opening_mulligan_to(
            STARTING_HAND
                .saturating_sub(usize::from(you.mulligans))
                .to_string(),
        ),
    };
    words.format(&message)
}

/// The line under the title about the opponent's declaration, if it has one to say. Arena's
/// opening has such a line for the opponent's mulligans. Arena has no free mulligan, so the
/// line for it is Vellum's own (UI Conventions, "A free mulligan"): without it, the opponent's
/// hand, which taking a free mulligan reveals, looked like hidden information shown by
/// mistake.
#[must_use]
pub fn note(view: &PlayerView, words: &Words) -> Option<String> {
    (view.players.at(Side::OPPONENT).mulligan == Declaration::WillFreeMulligan)
        .then(|| words.format(&Msg::hud_opening_opponent_free_mulligan()))
}

/// Whether the session marks the card in `slot` picked in `prompt`.
fn selected(prompt: &PromptView, slot: ObjectId) -> bool {
    (prompt.marks.iter())
        .any(|marked| marked.mark == Mark::Selected && marked.on == Subject::Object { slot })
}

/// The box `width` points wide that shows the scene object in `slot`, named for its card and
/// slot as a locator names a card ("Island #8"). The box takes no press: the card drawn in it
/// is the table's, and a click on it clicks the open prompt on the card (`Client::frame`).
fn card_box(view: &PlayerView, slot: ObjectId, (width, card): (f32, Card)) -> Element {
    let name = (view.objects.iter())
        .find(|object| object.slot == slot)
        .and_then(|object| object.name.as_deref())
        .unwrap_or("card");
    let mut element = Element::new(Role::Region)
        .name(&format!("{name} #{}", slot.0))
        .width(width)
        .height(width * card.height / card.width);
    element.show = Some(Show::object(ElementId(u32::from(slot.0))));
    element
}

/// An empty slot for a card still to be put on the bottom, `.opening-slot`.
fn empty_slot(at: usize, (width, card): (f32, Card)) -> Element {
    Element::new(Role::Region)
        .name(&format!("slot {}", at + 1))
        .width(width)
        .height(width * card.height / card.width)
        .background(color::BACKDROP)
        .passes(true)
}
