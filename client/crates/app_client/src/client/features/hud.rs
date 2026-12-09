//! Mounts the HUD floats and routes their updates.

use app_screens::performance::{FpsMonitor, FrameRates, MonitorInputs, MonitorView};
use game_hud::hud::FloatFeature;
use game_hud::hud::avatar_glow::AvatarGlows;
use game_hud::hud::banner::Banner;
use game_hud::hud::counts::CountFloats;
use game_hud::hud::inspector::{self, Inspector};
use game_hud::hud::notices::NoticeFloats;
use game_hud::hud::piles::PileCounts;
use game_hud::hud::steps;
use kit_scene::StateUpdate;
use kit_ui::element::Action;
use kit_ui::input::PointerKind;
use std::convert::Infallible;
use vellum_protocol::prompt::Click;

use super::super::input::{Node, ScenePoint};
use super::{Client, Features, Mounted, Placement, Registration, SlotOwner};

impl Client {
    /// An outside tap is captured by the modal drawer until it lifts. The table
    /// never receives either end of the tap.
    pub(in crate::client) fn dismiss_phase_drawer(&mut self, point: &ScenePoint) -> bool {
        if self.features.steps().open
            && point
                .released_by(|target| target.node)
                .map(|target| target.node)
                == Some(Node::Blocked)
        {
            self.dispatch(&Action::new(steps::Message::Close));
            return true;
        }
        false
    }

    /// A finger resting on a phase icon shows its tip until it starts to drag.
    pub(in crate::client) fn phase_tip_visible(&self, point: &ScenePoint) -> bool {
        point.pointer.kind != PointerKind::Touch
            || !self.features.steps().open
            || (point.pressed == point.target && point.drag.is_none())
    }
}

impl Registration {
    pub(super) const fn floating<F: Mounted + FloatFeature>(id: &'static str) -> Self {
        Self {
            owns_float: |id| F::floats().any(|float| float == id),
            view: |_, inputs| {
                let mut floats = F::floats().filter_map(|id| inputs.layer.float_element(id));
                let first = floats.next()?;
                if let Some(second) = floats.next() {
                    Some(
                        kit_ui::element::column()
                            .child(first)
                            .child(second)
                            .children(floats),
                    )
                } else {
                    Some(first)
                }
            },
            ..Self::of::<F>(id, Placement::Floating)
        }
    }
}

impl Features {
    pub fn update_fps_monitor(&mut self, rates: FrameRates) -> bool {
        self.slot::<FpsMonitor>().update(&rates).0
    }

    pub fn fps_monitor_view(
        &mut self,
        view: MonitorView,
        words: &game_table::words::Words,
    ) -> kit_ui::element::Element {
        self.slot::<FpsMonitor>()
            .view(MonitorInputs { view, words })
            .clone()
    }

    pub fn totals<U: StateUpdate<CountFloats>>(&mut self, update: U) -> U::Output {
        self.slot::<CountFloats>().apply(update)
    }

    pub fn piles(&self) -> &PileCounts {
        self.state_of::<PileCounts>()
    }

    pub fn update_piles<U: StateUpdate<PileCounts>>(&mut self, update: U) -> U::Output {
        self.slot::<PileCounts>().apply(update)
    }

    pub fn notices<U: StateUpdate<NoticeFloats>>(&mut self, update: U) -> U::Output {
        self.slot::<NoticeFloats>().apply(update)
    }

    /// The fades of the glows on the life orbs, which the frame draws (`hud::avatar_glow`).
    pub fn avatar_glows(&self) -> &AvatarGlows {
        self.state_of::<AvatarGlows>()
    }

    /// Whether the game's result is put aside to show the battlefield.
    pub fn result_aside(&self) -> bool {
        self.state_of::<game_hud::screens::game_over::GameOver>()
            .aside()
    }

    pub fn banner_state(&self) -> &Banner {
        self.state_of::<Banner>()
    }

    pub fn banner<U: StateUpdate<Banner>>(&mut self, update: U) -> U::Output {
        self.slot::<Banner>().apply(update)
    }

    pub fn inspector(&self) -> &Inspector {
        self.state_of::<Inspector>()
    }

    pub fn inspect(&mut self, message: &inspector::Message) {
        self.slot::<Inspector>().update(message);
    }

    pub fn update_inspector<U: StateUpdate<Inspector>>(&mut self, update: U) -> U::Output {
        self.slot::<Inspector>().apply(update)
    }

    pub fn draw_inspector(
        &mut self,
        input: inspector::Draw<'_>,
    ) -> [Option<kit_ui::input::FaceId>; 2] {
        let prompt = self.prompts.current();
        Inspector::slot_mut(&mut self.slots).apply(inspector::Draw { prompt, ..input })
    }
}

trait PassiveFloat:
    super::SlotOwner + FloatFeature<Command = Infallible, Request = Infallible>
{
}

impl PassiveFloat for PileCounts {}
impl PassiveFloat for NoticeFloats {}
impl PassiveFloat for Banner {}
impl PassiveFloat for AvatarGlows {}
impl PassiveFloat for Inspector {}
impl PassiveFloat for FpsMonitor {}

impl<F: PassiveFloat + 'static> Mounted for F {
    fn command(_: &mut Client, command: Infallible) {
        match command {}
    }

    fn request(_: &mut Client, request: Infallible) -> bool {
        match request {}
    }
}

impl Mounted for CountFloats {
    fn command(client: &mut Client, command: Click) {
        client.click(command);
    }

    fn request(_: &mut Client, request: Infallible) -> bool {
        match request {}
    }
}
