//! The manual table's turn controls (docs/ui-conventions.md, "Manual table turn controls"), as
//! the web's `registerTurn` and `nextPhaseLabel` (`ui/src/table/turn.ts`) work them:
//!
//! - The step track beside each player's life orb (`screens::table`) lights the
//!   table's phase in the active player's rows. A press on an icon sets the phase to that
//!   icon's (`step_command`). Cleanup, which the manual table has no phase for, sets the end
//!   step. A press on the lit Untap or Draw icon in the viewer's own turn also untaps their
//!   permanents or draws them a card.
//! - The Next button in the lower right (`next`) names the phase after the table's, and
//!   advances to it with the Next phase command, wrapping from the end step to Untap.

use glam::Vec2;
use kit_base::data::profiles::SlotName;
use vellum_protocol::protocol::{Answer, PlayerView, Side, TableAction, TablePhase, TableView};

use crate::features::table::Message as TableMessage;
use game_hud::hud::HudIn;
use kit_base::geometry::Rect;
use kit_base::tokens::{color, ratio, space, type_style};
use kit_ui::element::{Anchor, Element, Position, TextAlign, text};
use kit_ui::widgets::{primary, start_panel::small};

/// The phase each icon of the step track sets, by its index in the track
/// (`hud::steps::STEP_STOPS`): the last, cleanup, sets the end step, as the web maps it.
const PHASES: [TablePhase; 12] = [
    TablePhase::Untap,
    TablePhase::Upkeep,
    TablePhase::Draw,
    TablePhase::FirstMain,
    TablePhase::BeginningOfCombat,
    TablePhase::DeclareAttackers,
    TablePhase::DeclareBlockers,
    TablePhase::CombatDamage,
    TablePhase::EndOfCombat,
    TablePhase::SecondMain,
    TablePhase::End,
    TablePhase::End,
];

const CAPTION_HEIGHT: f32 = type_style::SCREEN_BODY.size * type_style::SCREEN_BODY.line_height;

/// The index in the step track of the icon `phase` lights: the first whose phase it is.
#[must_use]
pub fn icon_of(phase: TablePhase) -> usize {
    PHASES.iter().position(|&each| each == phase).unwrap_or(0)
}

/// The phase after `phase`, wrapping from the end step to Untap (`nextPhase`).
#[must_use]
pub fn next_phase(phase: TablePhase) -> TablePhase {
    PHASES[(icon_of(phase) + 1) % (PHASES.len() - 1)]
}

/// What the Next button says under its label for the phase after `phase`: the name the web's
/// `STEP_NAMES` (`ui/src/game/stepLabels.ts`) gives its step.
#[must_use]
pub const fn caption(phase: TablePhase) -> &'static str {
    match phase {
        TablePhase::Untap => "Untap",
        TablePhase::Upkeep => "Upkeep",
        TablePhase::Draw => "Draw",
        TablePhase::FirstMain => "Main 1",
        TablePhase::BeginningOfCombat => "Beginning of combat",
        TablePhase::DeclareAttackers => "Attackers",
        TablePhase::DeclareBlockers => "Blockers",
        TablePhase::CombatDamage => "Combat damage",
        TablePhase::EndOfCombat => "End of combat",
        TablePhase::SecondMain => "Main 2",
        TablePhase::End => "End step",
    }
}

/// The id of the table command a press on the icon at `at` of the step track gives, where
/// `active` says whether the icon is in the active player's rows: the phase command of the
/// icon's phase, except that on the viewer's own turn the lit Untap icon untaps the active
/// player's permanents and the lit Draw icon draws them a card (`phaseAction`).
#[must_use]
pub fn step_command(view: &PlayerView, at: u8, active: bool) -> &'static str {
    let Some(table) = view.table.as_ref() else {
        return "";
    };
    let at = usize::from(at);
    let phase = PHASES.get(at).copied().unwrap_or(TablePhase::Untap);
    let lit = active && at == icon_of(table.phase);
    match phase {
        TablePhase::Untap if lit && view.turn.active == Side::You => "phase.untap_active",
        TablePhase::Draw if lit && view.turn.active == Side::You => "phase.draw_active",
        _ => phase_command(phase),
    }
}

/// The id of the table command that sets `phase`.
const fn phase_command(phase: TablePhase) -> &'static str {
    match phase {
        TablePhase::Untap => "phase.untap",
        TablePhase::Upkeep => "phase.upkeep",
        TablePhase::Draw => "phase.draw",
        TablePhase::FirstMain => "phase.first_main",
        TablePhase::BeginningOfCombat => "phase.beginning_of_combat",
        TablePhase::DeclareAttackers => "phase.declare_attackers",
        TablePhase::DeclareBlockers => "phase.declare_blockers",
        TablePhase::CombatDamage => "phase.combat_damage",
        TablePhase::EndOfCombat => "phase.end_of_combat",
        TablePhase::SecondMain => "phase.second_main",
        TablePhase::End => "phase.end",
    }
}

/// The table actions of the Next phase command, or with `with_action` of Next phase with
/// action (`advancePhase`): the phase after the table's, and with an action, on the viewer's
/// own turn, untapping their permanents as it goes to Untap or drawing them a card as it goes
/// to Draw, both in one batch.
#[must_use]
pub fn advance(view: &PlayerView, with_action: bool) -> Vec<TableAction> {
    let Some(table) = view.table.as_ref() else {
        return Vec::new();
    };
    let next = next_phase(table.phase);
    let advance = TableAction::Phase { phase: next.into() };
    let action = match next {
        _ if !with_action || view.turn.active != Side::You => None,
        TablePhase::Untap => Some(super::commands::untap(view)),
        TablePhase::Draw => Some(TableAction::Draw {
            seat: super::commands::seat(view, Side::You),
            count: 1,
        }),
        _ => None,
    };
    match action {
        Some(action) => vec![TableAction::Batch {
            actions: vec![advance, action],
        }],
        None => vec![advance],
    }
}

/// Next, the keyboard shortcut and the command list all confirm the same
/// revision. Direct phase controls can also confirm a combat step.
pub(super) fn ai_answer(view: &PlayerView, command: &str) -> Option<Answer> {
    let table = view.table.as_ref()?;
    let ai = table.ai.as_ref()?;
    let advance = match command {
        "phase.next" | "phase.next_with_action" | "phase.next_turn" => true,
        "phase.declare_blockers" => table.phase == TablePhase::DeclareAttackers,
        "phase.combat_damage" => matches!(
            table.phase,
            TablePhase::DeclareAttackers | TablePhase::DeclareBlockers
        ),
        "phase.end_of_combat" => matches!(
            table.phase,
            TablePhase::DeclareBlockers | TablePhase::CombatDamage
        ),
        _ => false,
    };
    advance.then_some(Answer::AdvanceAi {
        session: ai.session,
        revision: ai.revision,
        pass: command == "phase.next_turn",
        with_action: command == "phase.next_with_action",
    })
}

/// The compact slot for Next, after clearing the table's resting cards.
#[must_use]
pub fn next_slot(hud: &HudIn<'_>) -> Option<Rect> {
    let mut preferred = hud.profile.slot(SlotName::ManualNext)?.rect;
    let bands = hud.profile.bands()?;
    // Keep the room between the two lines and the rim as the text grows. Placement uses
    // the taller touch target when finding a spot clear of the cards.
    let label_height =
        type_style::BUTTON.size * ratio::SMALL_SCALE * type_style::BUTTON.line_height;
    let extra = (label_height + CAPTION_HEIGHT) * (hud.font_scale - 1.0);
    preferred.y -= extra;
    preferred.height += extra;
    Some(super::profiles::next_slot(
        preferred,
        bands,
        hud.placement_scene,
    ))
}

/// Next advances to the phase named in its caption. Compact layouts put both labels
/// inside one touch target. Desktop keeps the caption below the dock's button.
#[must_use]
pub fn next(table: &TableView, hud: &HudIn<'_>, slot: Option<Rect>) -> Element {
    use game_hud::prompts::bar::{captioned_dock, dock_sized, turn_action};
    use kit_ui::layout::{DOCK_BOTTOM, DOCK_RIGHT};
    let press = table
        .ai
        .as_ref()
        .map_or(TableMessage::Next, |ai| TableMessage::AdvanceAi {
            session: ai.session,
            revision: ai.revision,
        });
    let button = primary("Next").on_press(press);
    let caption = match table.phase {
        TablePhase::End if table.ai.is_some() => "Pass turn",
        TablePhase::DeclareAttackers | TablePhase::DeclareBlockers if table.ai.is_some() => {
            "To Damage"
        }
        phase => caption(next_phase(phase)),
    };
    if let Some(slot) = slot {
        let caption_height = CAPTION_HEIGHT * hud.font_scale;
        let mut caption = text(caption)
            .style(type_style::SCREEN_BODY)
            .color(color::PRIMARY_INK)
            .text_align(TextAlign::Center)
            .position(Position::Absolute)
            .inset([None, Some(0.0), Some(0.0), Some(0.0)]);
        if hud.font_scale > 1.0 {
            // Fit long phase names on one line inside the button's rounded corners.
            caption.style.fit = true;
            caption = caption.height(caption_height).inset([
                None,
                Some(space::M),
                Some(0.0),
                Some(space::M),
            ]);
        }
        let mut button = small(button)
            .width(slot.width)
            .height(slot.height)
            .child(caption);
        button.style.padding = [0.0, 0.0, caption_height, 0.0];
        button.anchor = Some(Anchor::Point(Vec2::new(slot.x, slot.y), Vec2::ZERO));
        return button;
    }
    let mut dock = captioned_dock().child(turn_action(dock_sized(button), None, caption));
    let corner = Vec2::new(
        hud.window.size.width - DOCK_RIGHT,
        hud.window.size.height - DOCK_BOTTOM,
    );
    dock.anchor = Some(Anchor::Point(corner, Vec2::ONE));
    dock
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_next_phase_wraps_from_the_end_step_to_untap() {
        assert_eq!(
            next_phase(TablePhase::FirstMain),
            TablePhase::BeginningOfCombat
        );
        assert_eq!(next_phase(TablePhase::End), TablePhase::Untap);
    }
}
