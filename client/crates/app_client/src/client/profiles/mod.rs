//! Profile-specific projections of the resting table for screen placement.

use app_screens::screens::Screen;
use game_hud::art::orb;
use game_hud::hud::phase::{middle_band, phase_box};
use game_hud::hud::placement_scene::{Group, PlacementScene};
use game_hud::prompts::Piles;
use game_table::table::labels::ABILITY_ROLE;
use game_table::table::{Camera, Objects, PILE_IDS, PILE_SLOTS, PileShown};
use kit_base::data::profiles::{Piece, SlotName};
use kit_base::geometry::Rect;
use kit_frame::frame::{ElementId, Role, ability_element};
use vellum_protocol::PlayerView;
use vellum_protocol::protocol::{Side, ZoneName};

const SHOWN_BOARD_IDS: u32 = 1 << 31;

impl super::Client {
    /// Projects resting objects for compact control placement. Manual controls clear
    /// the cards still showing during the transition as well as the arriving view.
    pub(super) fn placement_scene(&self) -> Option<PlacementScene> {
        let profile = self.show.table().profile();
        profile.data().hud.floating_prompt?;
        let mut layout = PlacementScene::default();
        if self.probe.is_some() {
            layout.record();
        }
        let Some(update) = self.show.latest() else {
            return Some(layout);
        };
        let table = self.show.table();
        let camera = table.camera();
        // A prompt is laid out before its script plays. A card may land in a pile
        // during playback while the same prompt stays open.
        let latest = self.show.latest_objects();
        for index in 0..PILE_SLOTS {
            let (side, zone) = PileShown::of_index(index);
            let id = PILE_IDS + u32::try_from(index).expect("a few dozen pile slots");
            let coming = table
                .pile_in(latest, side, zone)
                .map(|(_, corners)| corners);
            let shown = table.pile(side, zone).map(|(_, corners)| corners);
            if let Some(corners) = coming {
                layout.register_pile(ElementId(id), corners);
            }
            if let Some(corners) = shown.filter(|corners| Some(*corners) != coming) {
                layout.register_pile(ElementId(SHOWN_BOARD_IDS + id), corners);
            }
        }
        let life = table.life_centre(Side::YOU);
        let scale = table.layout().play.life.orb_scale;
        let half_width = orb::ART[2] * scale / 2.0;
        let half_height = orb::ART[3] * scale / 2.0;
        let left = if self.features.screen == Screen::Table {
            profile.data().manual.map_or(half_width, |manual| {
                half_width.max(manual.pool_right + manual.pool_width)
            })
        } else {
            half_width
        };
        layout.register_viewer_controls(Rect {
            x: life.x - left,
            y: life.y - half_height,
            width: half_width + left,
            height: 2.0 * half_height,
        });
        let tray = self
            .features
            .prompts
            .answerable_prompt()
            .and_then(Piles::of);
        project(&mut layout, &update.view, latest, camera, 0, tray);
        if self.features.screen == Screen::Table
            && let Some(shown) = self
                .show
                .shown()
                .filter(|shown| !std::ptr::eq(*shown, update))
        {
            // Controls move when a view arrives, while the board can still be showing
            // the previous hand and battlefield. Give both sets of cards clearance.
            project(
                &mut layout,
                &shown.view,
                table.objects(),
                camera,
                SHOWN_BOARD_IDS,
                None,
            );
        }
        if self.features.screen == Screen::Game {
            let life = table.life_centre(Side::YOU);
            let scale = table.layout().play.life.orb_scale;
            let width = orb::ART[2] * scale;
            let height = orb::ART[3] * scale;
            layout.register_viewer_orb(Rect {
                x: life.x - width / 2.0,
                y: life.y - height / 2.0,
                width,
                height,
            });
        }
        if let Some(band) = middle_band(profile, &update.view).filter(|_| {
            self.features.screen == Screen::Game
                && profile.data().hud.table.contains(&Piece::Phase)
                && profile.slot(SlotName::PhaseIcon).is_none()
        }) {
            layout.phase(phase_box(band, update.view.shared.is_some()));
        }
        Some(layout)
    }
}

/// Adds each board's projected resting objects. The last displayed board uses a separate id
/// range so both positions can coexist when the same card moves between zones.
fn project(
    layout: &mut PlacementScene,
    view: &PlayerView,
    objects: &Objects,
    camera: &Camera,
    id_offset: u32,
    tray: Option<Piles<'_>>,
) {
    for object in &view.objects {
        let group = match object.zone {
            ZoneName::Battlefield if object.controller == Side::YOU => Group::YourRows,
            ZoneName::Battlefield => Group::TheirRows,
            ZoneName::Stack => Group::Stack,
            ZoneName::Hand if object.zone_side.unwrap_or(object.owner) == Side::YOU => Group::Hand,
            // Only the viewer's own hand row bounds the dock. The opponent's playable graveyard
            // cards lie in the opponent's hand row at the top of the table.
            _ if game_table::table::in_hand_fan(object)
                && game_table::table::Group::of_in(object, view.shared.is_some())
                    == Some(game_table::table::Group::Hand(Side::YOU)) =>
            {
                Group::Hand
            }
            _ => continue,
        };
        // A raised card keeps its zone in the view, but its tray pose is not a hand or row
        // obstacle. In particular, treating a tray card as part of the hand raises the dock
        // above the tray, where it can cover the browser toggle or leave the safe area.
        if tray.is_some_and(|piles| piles.contains(object.slot)) {
            continue;
        }
        if let Some(pose) = objects.card_pose(usize::from(object.slot.0)) {
            layout.object(
                ElementId(id_offset + u32::from(object.slot.0)),
                Role::Card,
                group,
                pose,
                camera.card_box(&pose).0,
            );
        }
    }
    for (id, pose) in objects.ability_poses() {
        layout.object(
            ElementId(id_offset + ability_element(id).0),
            ABILITY_ROLE,
            Group::Stack,
            pose,
            camera.card_box(&pose).0,
        );
    }
}
