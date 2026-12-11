//! The profile geometry of an anchored table.

use super::row;
use crate::table::{
    Across, HandData, Layout, PlayerAnchor, RegionFit, RowZoom, Seated, StackData, StackPlacement,
    TableShape, TraySpace, two_players,
};
use game_art::art::orb;
use kit_base::data::Card;
use kit_base::data::profiles::{Anchored, ProfileData, TrayTuning, anchored};
use kit_base::geometry::Window;
use kit_base::tokens::{size, space};
use kit_ui::layout::DOCK_RIGHT;
use vellum_protocol::protocol::Side;

/// The profile's table before any window-specific fitting.
pub(super) fn reference(profile: &ProfileData, data: &Anchored) -> Layout {
    let table = &profile.table;
    let piles = [data.piles.you, data.piles.opponent];
    let hands = [data.hand, data.opponent_hand];
    let seated = std::array::from_fn(|index| {
        let (pile, player) = (piles[index], data.players[index]);
        Seated {
            piles: [pile.outer, pile.middle, pile.inner],
            pile_scale: pile.scale,
            anchor: PlayerAnchor {
                life: player.life,
                pool: player.pool,
            },
            hand: hand(hands[index]),
        }
    });
    Layout {
        shape: TableShape::PerPlayerPiles,
        camera: table.camera,
        strip: table.strip,
        creatures: row(table.creatures, true),
        lands: row(table.lands, false),
        others: row(table.others, false),
        gap: table.gap,
        blocker_spacing: table.blocker_spacing,
        life_clearance: data.life_clearance,
        cloth: table.cloth,
        pile: table.pile,
        pile_step: table.pile_step,
        // A desktop row has room for a few creatures side by side.
        creatures_piled_from: crate::table::MOST_CREATURES_UNPILED,
        beneath_step: table.beneath_step,
        attachment_peek: table.attachment_peek,
        shared_piles: [
            data.shared_piles.centre,
            data.shared_piles.upper,
            data.shared_piles.lower,
        ],
        shared_pile_scale: data.shared_piles.scale,
        tray: tray(
            data.tray,
            table.tray_tuning,
            table.camera.card,
            profile.checks.target_points,
        ),
        stack: StackPlacement::Anchored(stack(data.stack)),
        regions: two_players(table.camera.required, seated),
        target: profile.checks.target_points,
        style: profile.table_style,
        play: profile.play,
        camera_area: None,
        revealed: None,
        region_fit: RegionFit::default(),
        row_zoom: Some(RowZoom::independent(data.least_row_scale)),
        bands: None,
        fitted_piles: None,
        tabletop_shade: None,
        pager: None,
        dock_room: 0.0,
        pile_room: 0.0,
        phase_room: 0.0,
    }
}

pub(super) fn tray(
    data: anchored::Tray,
    tuning: TrayTuning,
    card: Card,
    grid_target: f32,
) -> TraySpace {
    TraySpace {
        stage_height: data.stage_height,
        y: data.y,
        height: data.height,
        across: Across::Middle {
            half_most: data.half_most,
            stack_side: data.stack_side,
        },
        second: None,
        pick: None,
        most: data.most,
        least: data.least,
        gap: data.gap,
        least_step: 0.0,
        grid_target,
        heading: data.heading,
        tuning,
        card,
    }
}

fn hand(data: anchored::Hand) -> HandData {
    HandData {
        depth: data.depth,
        step_depth: data.step_depth,
        height: data.height,
        edge: data.edge,
        fan_radius: data.fan_radius,
        spacing: data.spacing,
        room: data.room,
        bias_degrees: data.bias_degrees,
        across: 0.0,
        clear_right: None,
        slide_below: None,
        ceiling: f32::INFINITY,
        back_left: None,
    }
}

/// The viewer's hand ends before the turn and pass-on buttons at the bottom right.
pub(super) fn hand_right(window: Window) -> f32 {
    // The round pass-on button sits one gap to the left of the turn button.
    window.size.width
        - window.safe_area.right
        - DOCK_RIGHT
        - size::BUTTON_WIDTH
        - space::M
        - size::BUTTON_HEIGHT
        - space::M
}

/// The bottom of the viewer's life orb and its two rows of phase stops, plus a gap.
pub(super) fn hand_top(window: Window, layout: &Layout) -> f32 {
    let scale = layout.play.life.orb_scale;
    let face = window.size.screen(layout.region(Side::YOU).anchor.life).y
        + orb::face_offset(Side::YOU) * scale;
    let orb = (orb::CORE_RY + orb::BEZEL) * scale;
    let stops = size::STEP + size::STEP_ROW_GAP / 2.0;
    face + orb.max(stops) + space::S
}

fn stack(data: anchored::Stack) -> StackData {
    StackData {
        depth: data.depth,
        step_depth: data.step_depth,
        height: data.height,
        right: data.right,
        foot: data.foot,
        top: data.top,
        step: data.step,
        reach: data.reach,
        lean: data.lean,
        spare: data.spare,
        least_scale: data.least_scale,
    }
}
