//! `Client::frame`, which builds the frame at a time from the table, the HUD and the flat layer,
//! and the helpers that draw the HUD's parts into it.

use app_screens::screens::Sheet;
use game_hud::hud::banner;
use game_hud::hud::{counts, notices, piles};
use game_manual::features::table::RefusalSound;
use game_play::play::Show;
use game_table::faces::CARD_BACK;
use kit_base::geometry::plane::ScreenPlane;
use kit_frame::frame::{ElementId, Frame, FrameBuilder, Wake};
use kit_scene::Tree;
use kit_ui::input::{FaceSize, Tier};
use kit_ui::layout::{self, Layer};

use super::{Client, Screen, features, own, result};

impl Client {
    /// The frame at `now`, in nanoseconds since the client started.
    pub fn frame(&mut self, now: u64) -> &Frame {
        if self.reuse_game_frame(now) {
            return &self.frame;
        }
        self.now = now;
        let hovered_pile = self.hovered_pile();
        self.features.begin_frame(now);
        // The table plays on its own clock, which the bug report stops (`bug`).
        let table_now = self.bug_frame(now);
        self.prepare_table(table_now);
        let reporting = self.bug_open();
        self.advance_gesture(now);
        self.close_log_for_inspector();
        self.advance_prompt(table_now);
        self.settle_pickup();
        self.table_frame(table_now);
        let seen_cards = self.seen_cards_mounted();
        self.show.cover_table(self.prompt_cover());
        let targets = self.features.prompts.targets(self.table_open());
        let transitioning = self.tick_layer(now)
            | self.shake_button(table_now)
            | self.routes.scrolling.moving(now, &self.data().pointer);
        self.show.advance_pointer(table_now);
        self.show.advance_slide(table_now);
        self.inspect(table_now);
        self.viewing_frame(table_now);
        self.pose_opening_coin(table_now);
        self.layer
            .visit_shows(|placement| self.show.update_show(placement));
        let visible = self.hud_shown();
        // The guided start's opening and an open pile viewer cover the table's life totals and
        // pile counts, not notices.
        let counted = visible && !self.guided_start() && self.features.viewer().open().is_none();
        let manual = self.features.screen == Screen::Table;
        let card = self.data().card.size();
        // Tideglass Observatory is the third image in the shipped table array.
        // A session's own table always takes precedence over this menu background.
        let floor = self.menu_location().map(|_| 2);
        let focus = self.focus_shown().then(|| self.layer.focused()).flatten();
        let mut builder = FrameBuilder::new(&mut self.frame, self.tier, card);
        // The flat layer is placed for the table's camera, so the frame takes it even when no
        // game view writes the table, as on the start screen (the "layer drawn" check).
        builder.camera(self.show.table().camera().view_projection);
        builder.sounds(self.features.update_table(RefusalSound));
        let show_hands = self.features.sheet != Some(Sheet::Analytics);
        self.show
            .frame_with_floor(table_now, show_hands, floor, &mut builder);
        // The frame may have played its scripts out, which opens the layer (`PromptCover`).
        let covers = self.show.table().prompt_covers();
        // Elements anchored to a card, an ability or a player stand where the table drew it.
        let table = self.show.table();
        table.write_hud_anchors(&mut builder, visible);
        if manual {
            table.write_drop_regions(&mut builder);
        }
        self.layer
            .follow(|subject| game_hud::hud::anchors::spot_of(&builder, subject));
        update_hud_features(
            &mut self.features,
            &mut self.layer,
            (&self.show, &builder),
            (table_now, self.tier),
            (visible, counted, covers, hovered_pile),
            targets,
            &self.words,
        );
        Tree::solve_float_anchors(&mut self.layer, &builder);
        let (layout_nodes, text_runs) = self.layer.take_work();
        builder.layout_work(layout_nodes, text_runs);
        builder.placement_work(table.take_placed(), self.show.take_compiled());
        builder.focus_work(self.features.navigation.take_probes());
        // The bug report is drawn whether or not the table has settled (`bug`). Hold back prompts
        // that wait for the table until `viewing_frame` has rebuilt the opening screen for any
        // script that just finished playing, so Keep cannot be pressed before the opening
        // places the hand's cards in its boxes.
        let settled = self.show.settled() && !self.features.opening.view_pending(&self.show);
        self.features.layer_open = reporting || settled || seen_cards;
        own::focus_catalog_prompt(&mut self.features, &mut self.layer, settled);
        let faces = self.show.faces();
        // While scripts play only what waits for the table (`Element::waits`) is left out.
        let face_layers = |face, size| match size {
            FaceSize::Board => faces.board_layer_of(face),
            FaceSize::Full => faces.full_layer_of(face),
        };
        let layers = layout::FaceLayers {
            back: CARD_BACK,
            layer: &face_layers,
        };
        let plane = table.camera().screen_plane();
        let orbs = visible && !manual;
        let open = layer_open(&self.features, reporting);
        self.layer
            .write_with(&mut builder, &plane, open, Some(&layers), |builder| {
                draw_orb_effects(&self.show, &self.features, (table_now, orbs), builder);
                result::write(&self.show, &self.features, table_now, &plane, builder);
                if orbs {
                    game_hud::hud::orb_marks::write(
                        self.show.lit(),
                        self.show.focused_player(),
                        table_now,
                        table,
                        &plane,
                        self.layer.icons(),
                        builder,
                    );
                }
            });
        self.features
            .draw_menu(focus, now, reporting, &plane, &mut builder);
        builder.finish();
        self.follow_entry();
        self.finish_frame(table_now, transitioning);
        self.update_navigation(transitioning);
        self.place_story();
        &self.frame
    }

    /// On the phone, an inspected card and the log sheet cannot cover one another.
    fn close_log_for_inspector(&mut self) {
        if self.features.inspector().pinned()
            && self.features.game_log_open()
            && self.show.table().profile().size_class()
                == kit_base::data::profiles::SizeClass::Compact
        {
            self.dispatch(&kit_ui::element::Action::new(
                game_hud::hud::log::Message::Close,
            ));
        }
    }

    /// Updates hover over the drawn frame and schedules its successor.
    fn finish_frame(&mut self, table_now: u64, transitioning: bool) {
        // This frame may have played the game's last script out, which starts the result music.
        self.refresh_music();
        self.features.prompts.placed_let_go(&mut self.show);
        let hover_pose_changed = self.point_hover(table_now);
        // The inspector and a pile's count follow what was just found under the pointer in the
        // next frame, and a prompt whose view has just played out draws its marks in it.
        let own_due = self.features.prompts.due() && self.show.settled();
        let inspecting = self.features.inspector().needs_frame(self.hovered_slot());
        let opening_pending = self.features.opening.view_pending(&self.show);
        self.wake = if transitioning
            || hover_pose_changed
            || self.seen_cards_need_layout(table_now)
            || own_due
            || opening_pending
            || inspecting
            || self
                .features
                .piles()
                .due(self.show.pointer().hovered_pile())
        {
            Wake::Now
        } else {
            self.timed_wake(table_now)
        };
    }
}

/// Draws the life orbs' turn and decision glows and the AI thinking indicator.
fn draw_orb_effects(
    show: &Show,
    features: &features::Features,
    (now, orbs): (u64, bool),
    builder: &mut FrameBuilder<'_>,
) {
    let table = show.table();
    let plane = table.camera().screen_plane();
    features.avatar_glows().write(
        &game_hud::hud::avatar_glow::Draws {
            table,
            plane: &plane,
            view: show.shown().map(|update| &update.view),
            latest: show.latest().map(|update| &update.view),
            now,
            shown: orbs && !features.opening.shown,
            defeated: defeated(show, features, now),
        },
        builder,
    );
    features
        .banner_state()
        .draw_thinking(table, &plane, now, builder);
}

/// How dark each seat's orb has gone for losing the game.
fn defeated(show: &Show, features: &features::Features, now: u64) -> [f32; 2] {
    features.avatar_glows().defeat_levels(
        (
            show.shown().map(|update| &update.view),
            show.latest().map(|update| &update.view),
        ),
        show.lit(),
        now,
        &show.table().data().hud.avatar_glow,
    )
}

/// Updates the HUD features (totals, piles, notices, rows and banner) for the current frame.
fn update_hud_features(
    features: &mut features::Features,
    layer: &mut Layer,
    (show, builder): (&Show, &FrameBuilder<'_>),
    (table_now, tier): (u64, Tier),
    (visible, counted, covers, hovered_pile): (bool, bool, bool, Option<usize>),
    targets: [bool; kit_ui::element::floats::SIDES],
    words: &game_table::words::Words,
) {
    let table = show.table();
    // Each total shows what `prepare` laid out, over the opening too, as the web's does.
    let opening = features.opening.shown;
    let defeated = defeated(show, features, table_now);
    features.totals(counts::Draw {
        layer,
        counts: show.counts(),
        effects: show.effects(),
        now: table_now,
        table,
        tier,
        visible: counted,
        targets,
        dimmed: opening,
        defeated,
        words,
    });
    features.update_piles(piles::Draw {
        layer,
        table,
        hovered: hovered_pile,
        visible: counted && !covers && !features.game_log_open(),
        stack_count: show.counts().stack,
        stack_items: show.counts().stack_items,
        words: show.words(),
    });
    features.notices(notices::Draw {
        layer,
        notices: show.notices(),
        now: table_now,
        table,
        visible,
    });
    // Solve the HUD floats' anchors before sampling the step banner so that `Banner::write`
    // sees the opponent's life-change popup at its current-frame box rather than None or a
    // previous frame's position.
    Tree::solve_float_anchors(layer, builder);
    let manual = features.screen == Screen::Table;
    features.banner(banner::Draw {
        layer,
        view: show.shown().map(|update| &update.view),
        latest: show.latest().map(|update| &update.view),
        now: table_now,
        visible,
        allow_thinking: !manual,
        orb_scale: table.layout().play.life.orb_scale,
        tuning: table.data().hud,
        hangs_from: table.combat_banner_point(),
    });
}

impl features::Features {
    fn draw_menu(
        &mut self,
        focus: Option<ElementId>,
        now: u64,
        reporting: bool,
        plane: &ScreenPlane,
        builder: &mut FrameBuilder<'_>,
    ) {
        let live = !reporting || self.bug().card();
        if let Some(menu) = &mut self.menu {
            if (self.screen == menu.page.screen()
                || self.screen == Screen::Lobby
                || self.sheet == Some(Sheet::Analytics))
                && !self.background.unfocused
                && !self.background.suspended
                && live
            {
                menu.motion.write(now, menu.pointer, focus, plane, builder);
            } else {
                menu.motion.pause();
            }
        }
    }
}

/// The bug report freezes the screen. Keep hidden prompts hidden until play resumes.
fn layer_open(features: &features::Features, reporting: bool) -> bool {
    if reporting {
        features.bug().screen_open
    } else {
        features.layer_open
    }
}
