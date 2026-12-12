//! Mounts the Analytics prompt over the screen and passes its answer to the client.

use app_screens::screens::analytics::{self, AnalyticsSheet};

use kit_ui::element::Element;

use super::{Client, Features, Mounted, ViewInputs};

impl Mounted for AnalyticsSheet {
    fn mounted_view<'a>(features: &'a mut Features, inputs: ViewInputs<'_>) -> Option<&'a Element> {
        let menu = features.menu.is_some();
        Some(features.slot::<Self>().view(analytics::Inputs {
            window: inputs.window,
            words: inputs.hud.words.clone(),
            layout: analytics::Layout::new(inputs.profile, menu),
        }))
    }

    fn command(_: &mut Client, command: Self::Command) {
        match command {}
    }

    fn request(client: &mut Client, request: Self::Request) -> bool {
        match request {
            analytics::Request::Open => {
                client.change_sheet(Some(app_screens::screens::Sheet::Analytics))
            }
            analytics::Request::Answer(yes) => client.answer_analytics(yes),
        }
    }
}

impl Features {
    /// The Analytics prompt's state: whether there is a destination and a match was chosen.
    pub fn analytics(&self) -> &analytics::State {
        self.state_of::<AnalyticsSheet>()
    }
}

impl Client {
    pub(in crate::client) fn update_analytics(&mut self, message: analytics::Message) {
        super::update::<AnalyticsSheet>(self, &message);
    }
}
